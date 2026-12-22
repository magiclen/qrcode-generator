use alloc::{collections::VecDeque, vec, vec::Vec};

#[cfg(feature = "qr")]
use super::QrVersion;
#[cfg(feature = "kanji")]
use super::is_legacy_byte_character;
use super::{EciAssignment, Mode, Segment, alphanumeric_value, is_latin1_character, mode_rank};
use crate::EncodeError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Profile {
    mode_bits: u8,
    cci:       [u8; 4],
}

impl Profile {
    #[cfg(feature = "qr")]
    #[inline]
    pub(crate) const fn qr(version: QrVersion) -> Self {
        Self {
            mode_bits: 4,
            cci:       [
                Mode::Numeric.cci_bits(version),
                Mode::Alphanumeric.cci_bits(version),
                Mode::Byte.cci_bits(version),
                Mode::Kanji.cci_bits(version),
            ],
        }
    }

    #[cfg(feature = "rmqr")]
    #[inline]
    pub(crate) const fn rmqr(cci: [u8; 4]) -> Self {
        Self {
            mode_bits: 3,
            cci,
        }
    }

    #[inline]
    pub(crate) const fn cci_bits(self, mode: Mode) -> u8 {
        match mode {
            Mode::Numeric => self.cci[0],
            Mode::Alphanumeric => self.cci[1],
            Mode::Byte => self.cci[2],
            Mode::Kanji => self.cci[3],
            Mode::Eci => 0,
        }
    }

    #[inline]
    const fn overhead_bits(self, mode: Mode) -> usize {
        self.mode_bits as usize + self.cci_bits(mode) as usize
    }

    #[inline]
    const fn eci_bits(self) -> usize {
        self.mode_bits as usize + 8
    }
}

// The character interpretation in force, following the strict ECI semantics of ISO/IEC 18004.
// `Default` means no ECI header has been emitted yet, so byte data reads as ISO-8859-1; it can switch to an explicit ECI later, so it never uses Kanji mode.
// `Legacy` means the whole symbol carries no ECI header, so Kanji mode reads as Shift JIS and bytes avoid the Shift JIS lead bytes E0 to EB.
// The other states are entered by emitting the matching character set ECI header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Interpretation {
    Default,
    #[cfg(feature = "kanji")]
    Legacy,
    Latin1,
    Utf8,
    #[cfg(feature = "kanji")]
    ShiftJis,
}

impl Interpretation {
    #[cfg(feature = "kanji")]
    const ALL: [Self; 5] = [Self::Default, Self::Legacy, Self::Latin1, Self::Utf8, Self::ShiftJis];
    #[cfg(not(feature = "kanji"))]
    const ALL: [Self; 3] = [Self::Default, Self::Latin1, Self::Utf8];
    // Interpretations whose byte segments hold one Table 6 byte per character.
    #[cfg(feature = "kanji")]
    const CHARACTER_BYTES: [Self; 3] = [Self::Default, Self::Legacy, Self::Latin1];
    #[cfg(not(feature = "kanji"))]
    const CHARACTER_BYTES: [Self; 2] = [Self::Default, Self::Latin1];
    const COUNT: usize = Self::ALL.len();

    #[inline]
    const fn index(self) -> usize {
        self as usize
    }

    // Reports whether this is the interpretation of a symbol that never declares an ECI.
    #[inline]
    const fn is_legacy(self) -> bool {
        #[cfg(feature = "kanji")]
        {
            matches!(self, Self::Legacy)
        }
        #[cfg(not(feature = "kanji"))]
        {
            false
        }
    }

    // Returns the ECI assignment that this interpretation declares, or `None` for the default ones.
    #[inline]
    const fn eci(self) -> Option<EciAssignment> {
        match self {
            Self::Default => None,
            #[cfg(feature = "kanji")]
            Self::Legacy => None,
            Self::Latin1 => Some(EciAssignment::ISO_8859_1),
            Self::Utf8 => Some(EciAssignment::UTF_8),
            #[cfg(feature = "kanji")]
            Self::ShiftJis => Some(EciAssignment::SHIFT_JIS),
        }
    }
}

// Selects the interpretations a text plan may start in.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Start {
    // A standalone symbol, which may stay free of ECI headers to use Kanji mode, or start in the default interpretation.
    Free,
    // The default interpretation without Kanji mode, which may switch to explicit ECIs later.
    #[cfg_attr(not(feature = "qr"), allow(dead_code))]
    Default,
    // The default interpretation without Kanji mode or any ECI header, as in a Structured Append part that must not start an ECI.
    #[cfg_attr(not(feature = "qr"), allow(dead_code))]
    DefaultEciFree,
    // An explicit ECI header must start the data, as in a Structured Append part after an earlier ECI.
    #[cfg_attr(not(feature = "qr"), allow(dead_code))]
    Explicit,
    // A symbol without any ECI header that may use Kanji mode, as in a Structured Append sequence without ECI headers.
    #[cfg(feature = "kanji")]
    #[cfg_attr(not(feature = "qr"), allow(dead_code))]
    Legacy,
}

#[derive(Clone, Copy)]
struct TextStep {
    bits:                    usize,
    switches:                usize,
    segments:                usize,
    previous_position:       usize,
    previous_interpretation: Interpretation,
    mode:                    Mode,
    interpretation:          Interpretation,
    switched:                bool,
}

// One queued segment start with the end-dependent cost term removed, so entries compare independently of the end.
#[derive(Clone, Copy)]
struct QueueEntry {
    cost:       isize,
    switches:   usize,
    segments:   usize,
    start:      usize,
    // The start position measured in the coordinate of its queue: characters, UTF-8 bytes, Shift JIS bytes or encoded counts.
    coordinate: usize,
    step:       TextStep,
    active:     Interpretation,
}

impl QueueEntry {
    #[inline]
    const fn key(self) -> (isize, usize, usize, usize) {
        (self.cost, self.switches, self.segments, self.start)
    }
}

#[inline]
fn push_entry(queue: &mut VecDeque<QueueEntry>, entry: QueueEntry) {
    while queue.back().is_some_and(|back| back.key() > entry.key()) {
        queue.pop_back();
    }

    queue.push_back(entry);
}

// Per-character tables of one text, shared by the plans for every profile and by their reconstruction.
pub(crate) struct TextTables<'a> {
    text:         &'a str,
    fnc1:         bool,
    // Whether any character has no Table 6 byte or fits Kanji mode, so that an ECI header could shorten the plan.
    eci_may_help: bool,
    offsets:      Vec<usize>,
    // Whether a character has a Table 6 byte for the default and ECI 000003 interpretations.
    latin1_ok:    Vec<bool>,
    // Whether a character has a byte that cannot be read as a Shift JIS lead byte next to Kanji mode data.
    #[cfg(feature = "kanji")]
    legacy_ok:    Vec<bool>,
    digit:        Vec<bool>,
    alnum_ok:     Vec<bool>,
    // Prefix sums of encoded alphanumeric characters; FNC1 doubles a literal percent.
    alnum_prefix: Vec<usize>,
    #[cfg(feature = "kanji")]
    kanji_ok:     Vec<bool>,
    #[cfg(feature = "kanji")]
    sjis_ok:      Vec<bool>,
    // Prefix sums of Shift JIS byte lengths; positions after an unencodable character keep the previous sum.
    #[cfg(feature = "kanji")]
    sjis_prefix:  Vec<usize>,
}

impl<'a> TextTables<'a> {
    pub(crate) fn new(text: &'a str, fnc1: bool) -> Self {
        let mut offsets: Vec<usize> = text.char_indices().map(|(offset, _)| offset).collect();

        offsets.push(text.len());

        let length = offsets.len() - 1;
        let mut latin1_ok = Vec::with_capacity(length);
        #[cfg(feature = "kanji")]
        let mut legacy_ok = Vec::with_capacity(length);
        let mut digit = Vec::with_capacity(length);
        let mut alnum_ok = Vec::with_capacity(length);
        let mut alnum_prefix = Vec::with_capacity(length + 1);
        #[cfg(feature = "kanji")]
        let mut kanji_ok = Vec::with_capacity(length);
        #[cfg(feature = "kanji")]
        let mut sjis_ok = Vec::with_capacity(length);
        #[cfg(feature = "kanji")]
        let mut sjis_prefix = Vec::with_capacity(length + 1);

        alnum_prefix.push(0);
        #[cfg(feature = "kanji")]
        sjis_prefix.push(0);

        for character in text.chars() {
            latin1_ok.push(is_latin1_character(character));
            #[cfg(feature = "kanji")]
            legacy_ok.push(is_legacy_byte_character(character));
            digit.push(character.is_ascii_digit());

            let byte = character as u32;
            let eligible = character.is_ascii()
                && (alphanumeric_value(byte as u8).is_some() || (fnc1 && byte == 0x1D));

            alnum_ok.push(eligible);

            let encoded = usize::from(eligible) * (1 + usize::from(fnc1 && character == '%'))
                + usize::from(!eligible);

            alnum_prefix
                .push(alnum_prefix.last().copied().expect("the prefix starts at zero") + encoded);

            #[cfg(feature = "kanji")]
            {
                let (kanji, sjis_length) = sjis_classification(character);

                kanji_ok.push(kanji);

                let previous = sjis_prefix.last().copied().expect("the prefix starts at zero");

                match sjis_length {
                    Some(bytes) => {
                        sjis_ok.push(true);
                        sjis_prefix.push(previous + bytes);
                    },
                    None => {
                        sjis_ok.push(false);
                        sjis_prefix.push(previous);
                    },
                }
            }
        }

        let eci_may_help = latin1_ok.contains(&false);
        #[cfg(feature = "kanji")]
        let eci_may_help = eci_may_help || kanji_ok.contains(&true);

        Self {
            text,
            fnc1,
            eci_may_help,
            offsets,
            latin1_ok,
            #[cfg(feature = "kanji")]
            legacy_ok,
            digit,
            alnum_ok,
            alnum_prefix,
            #[cfg(feature = "kanji")]
            kanji_ok,
            #[cfg(feature = "kanji")]
            sjis_ok,
            #[cfg(feature = "kanji")]
            sjis_prefix,
        }
    }
}

// Reports Kanji mode eligibility and the ECI 20 byte segment length of a character with one Shift JIS conversion.
#[cfg(feature = "kanji")]
fn sjis_classification(character: char) -> (bool, Option<usize>) {
    match character {
        // JIS8 reads 5C and 7E as the yen sign and the overline.
        '\\' | '~' => (false, None),
        _ if character.is_ascii() => (false, Some(1)),
        // Every accepted two-byte value lies inside the Kanji mode ranges.
        _ => match super::shift_jis_encoding(character) {
            Some((_, length)) => (length == 2, Some(length)),
            None => (false, None),
        },
    }
}

pub(crate) fn text(
    tables: &TextTables<'_>,
    profile: Profile,
    start: Start,
) -> Result<Vec<Segment>, EncodeError> {
    let best = text_steps(tables, profile, start);
    let length = tables.offsets.len() - 1;
    let mut final_choice: Option<(Interpretation, TextStep)> = None;

    // The iteration order makes ties prefer the default interpretation, then the lowest ECI usage.
    for interpretation in Interpretation::ALL {
        if let Some(step) = best[length][interpretation.index()]
            && final_choice.is_none_or(|(_, current)| {
                (step.bits, step.switches, step.segments)
                    < (current.bits, current.switches, current.segments)
            })
        {
            final_choice = Some((interpretation, step));
        }
    }

    let (final_interpretation, _) = final_choice
        .ok_or(EncodeError::DataTooLong {
            required_bits: None, capacity_bits: 0
        })?;

    // Backtracking also recovers the interpretation selected before the first segment.
    let mut edges = Vec::new();
    let mut position = length;
    let mut interpretation = final_interpretation;

    while position != 0 {
        let step = best[position][interpretation.index()].expect("the final state is reachable");
        edges.push((step.previous_position, position, step));
        position = step.previous_position;
        interpretation = step.previous_interpretation;
    }

    edges.reverse();

    let mut result = Vec::new();

    if let Some(assignment) = interpretation.eci() {
        result.push(Segment::eci(assignment));
    }

    for (start, end, step) in edges {
        if step.switched {
            result.push(Segment::eci(
                step.interpretation.eci().expect("switched edges declare an explicit ECI"),
            ));
        }

        let slice = &tables.text[tables.offsets[start]..tables.offsets[end]];

        result.push(match step.mode {
            Mode::Numeric => Segment::numeric(slice)?,
            Mode::Alphanumeric if tables.fnc1 => Segment::fnc1_alphanumeric(slice.as_bytes())?,
            Mode::Alphanumeric => Segment::alphanumeric(slice)?,
            Mode::Byte => match step.interpretation {
                Interpretation::Utf8 => Segment::bytes(slice.as_bytes()),
                #[cfg(feature = "kanji")]
                Interpretation::ShiftJis => {
                    // Each character reuses the conversion that admitted it, so the bytes match the planned length.
                    let mut bytes = Vec::with_capacity(slice.len());

                    for character in slice.chars() {
                        let (encoded, length) = super::shift_jis_encoding(character)
                            .expect("Shift JIS byte segments hold encodable characters");

                        bytes.extend_from_slice(&encoded[..length]);
                    }

                    Segment::bytes(&bytes)
                },
                // The default, Legacy and Latin-1 interpretations hold one Table 6 byte per character.
                _ => {
                    let bytes: Vec<u8> = slice.chars().map(|character| character as u8).collect();
                    Segment::bytes(&bytes)
                },
            },
            #[cfg(feature = "kanji")]
            Mode::Kanji => Segment::kanji(slice)?,
            #[cfg(not(feature = "kanji"))]
            Mode::Kanji => unreachable!(),
            Mode::Eci => unreachable!(),
        });
    }
    Ok(result)
}

// Returns the fewest bits of every text prefix, indexed by its character count, or `None` for a prefix without a plan.
// Dropping the last character of a plan never adds bits, so the costs never decrease along the text.
#[cfg_attr(not(feature = "qr"), allow(dead_code))]
pub(crate) fn text_costs(
    text: &str,
    profile: Profile,
    fnc1: bool,
    start: Start,
) -> Vec<Option<usize>> {
    let best = text_steps(&TextTables::new(text, fnc1), profile, start);

    best.iter().map(|steps| steps.iter().flatten().map(|step| step.bits).min()).collect()
}

// Runs the text dynamic program, keeping the shortest path to every position for every interpretation.
fn text_steps(
    tables: &TextTables<'_>,
    profile: Profile,
    start: Start,
) -> Vec<[Option<TextStep>; Interpretation::COUNT]> {
    let length = tables.offsets.len() - 1;

    // Without such a character, the default interpretation holds the whole text and an ECI header only adds bits.
    let start = match start {
        Start::Free | Start::Default if !tables.eci_may_help => Start::DefaultEciFree,
        _ => start,
    };

    // Each position keeps the shortest path for every interpretation that can be in force there.
    let mut best = vec![[None; Interpretation::COUNT]; length + 1];

    // Whether a Kanji mode character appears at or after each position.
    #[cfg(feature = "kanji")]
    let kanji_ahead = {
        let mut result = vec![false; length + 1];

        for position in (0..length).rev() {
            result[position] = tables.kanji_ok[position] || result[position + 1];
        }

        result
    };

    let initial = |interpretation| TextStep {
        bits: 0,
        switches: 0,
        segments: 0,
        previous_position: 0,
        previous_interpretation: interpretation,
        mode: Mode::Byte,
        interpretation,
        switched: false,
    };

    match start {
        Start::Free => {
            best[0][Interpretation::Default.index()] = Some(initial(Interpretation::Default));

            // Legacy only differs from the default interpretation through Kanji mode.
            #[cfg(feature = "kanji")]
            if kanji_ahead[0] {
                best[0][Interpretation::Legacy.index()] = Some(initial(Interpretation::Legacy));
            }
        },
        Start::Default | Start::DefaultEciFree => {
            best[0][Interpretation::Default.index()] = Some(initial(Interpretation::Default));
        },
        #[cfg(feature = "kanji")]
        Start::Legacy => {
            best[0][Interpretation::Legacy.index()] = Some(initial(Interpretation::Legacy));
        },
        // A following Structured Append symbol must declare the interpretation that starts its data.
        Start::Explicit => {
            for interpretation in Interpretation::ALL {
                if interpretation.eci().is_some() {
                    best[0][interpretation.index()] = Some(TextStep {
                        bits: profile.eci_bits(),
                        switches: 1,
                        segments: 1,
                        ..initial(interpretation)
                    });
                }
            }
        },
    }

    let allow_eci = start != Start::DefaultEciFree;

    let eci_bits = profile.eci_bits();
    let numeric_overhead = profile.overhead_bits(Mode::Numeric);
    let alnum_overhead = profile.overhead_bits(Mode::Alphanumeric);
    let byte_overhead = profile.overhead_bits(Mode::Byte);
    #[cfg(feature = "kanji")]
    let kanji_overhead = profile.overhead_bits(Mode::Kanji);

    let numeric_window = max_count(Mode::Numeric, profile);
    let alnum_window = max_count(Mode::Alphanumeric, profile);
    let byte_window = max_count(Mode::Byte, profile);
    #[cfg(feature = "kanji")]
    let kanji_window = max_count(Mode::Kanji, profile);

    // One monotonic queue per target keeps the cheapest in-range segment start, making every edge O(1) amortized.
    let mut byte_queues: [VecDeque<QueueEntry>; Interpretation::COUNT] =
        core::array::from_fn(|_| VecDeque::new());
    let mut numeric_queues: [[VecDeque<QueueEntry>; 3]; Interpretation::COUNT] =
        core::array::from_fn(|_| core::array::from_fn(|_| VecDeque::new()));
    let mut alnum_queues: [[VecDeque<QueueEntry>; 2]; Interpretation::COUNT] =
        core::array::from_fn(|_| core::array::from_fn(|_| VecDeque::new()));
    // Kanji mode is only valid in a symbol without ECI headers or under an explicit Shift JIS ECI.
    #[cfg(feature = "kanji")]
    let mut kanji_queues: [VecDeque<QueueEntry>; 2] = [VecDeque::new(), VecDeque::new()];

    for position in 0..=length {
        if position >= 1 {
            // Byte edges targeting Default, Legacy and Latin1 measure the segment in characters.
            for target in Interpretation::CHARACTER_BYTES {
                let queue = &mut byte_queues[target.index()];

                while queue.front().is_some_and(|entry| entry.coordinate + byte_window < position) {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    let switched = entry.active != target;

                    update_text(
                        &mut best[position][target.index()],
                        entry.step,
                        entry.start,
                        entry.active,
                        Mode::Byte,
                        target,
                        switched,
                        usize::from(switched) * eci_bits
                            + byte_overhead
                            + (position - entry.coordinate) * 8,
                    );
                }
            }

            // Byte edges targeting Utf8 measure the segment in UTF-8 bytes.
            {
                let coordinate = tables.offsets[position];
                let queue = &mut byte_queues[Interpretation::Utf8.index()];

                while queue.front().is_some_and(|entry| entry.coordinate + byte_window < coordinate)
                {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    let switched = entry.active != Interpretation::Utf8;

                    update_text(
                        &mut best[position][Interpretation::Utf8.index()],
                        entry.step,
                        entry.start,
                        entry.active,
                        Mode::Byte,
                        Interpretation::Utf8,
                        switched,
                        usize::from(switched) * eci_bits
                            + byte_overhead
                            + (coordinate - entry.coordinate) * 8,
                    );
                }
            }

            // Byte edges targeting ShiftJis measure the segment in Shift JIS bytes.
            #[cfg(feature = "kanji")]
            {
                let coordinate = tables.sjis_prefix[position];
                let queue = &mut byte_queues[Interpretation::ShiftJis.index()];

                while queue.front().is_some_and(|entry| entry.coordinate + byte_window < coordinate)
                {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    let switched = entry.active != Interpretation::ShiftJis;

                    update_text(
                        &mut best[position][Interpretation::ShiftJis.index()],
                        entry.step,
                        entry.start,
                        entry.active,
                        Mode::Byte,
                        Interpretation::ShiftJis,
                        switched,
                        usize::from(switched) * eci_bits
                            + byte_overhead
                            + (coordinate - entry.coordinate) * 8,
                    );
                }
            }

            // Numeric and alphanumeric segments never change the interpretation in force.
            for state in Interpretation::ALL {
                for queue in &mut numeric_queues[state.index()] {
                    while queue.front().is_some_and(|entry| entry.start + numeric_window < position)
                    {
                        queue.pop_front();
                    }

                    if let Some(entry) = queue.front().copied() {
                        update_text(
                            &mut best[position][state.index()],
                            entry.step,
                            entry.start,
                            state,
                            Mode::Numeric,
                            state,
                            false,
                            numeric_overhead + numeric_bits(position - entry.start),
                        );
                    }
                }

                let encoded = tables.alnum_prefix[position];

                for queue in &mut alnum_queues[state.index()] {
                    while queue
                        .front()
                        .is_some_and(|entry| entry.coordinate + alnum_window < encoded)
                    {
                        queue.pop_front();
                    }

                    if let Some(entry) = queue.front().copied() {
                        update_text(
                            &mut best[position][state.index()],
                            entry.step,
                            entry.start,
                            state,
                            Mode::Alphanumeric,
                            state,
                            false,
                            alnum_overhead + alphanumeric_bits(encoded - entry.coordinate),
                        );
                    }
                }
            }

            #[cfg(feature = "kanji")]
            {
                // Kanji edges in a symbol without ECI headers need no ECI header.
                let queue = &mut kanji_queues[0];

                while queue.front().is_some_and(|entry| entry.start + kanji_window < position) {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    update_text(
                        &mut best[position][Interpretation::Legacy.index()],
                        entry.step,
                        entry.start,
                        entry.active,
                        Mode::Kanji,
                        Interpretation::Legacy,
                        false,
                        kanji_overhead + (position - entry.start) * 13,
                    );
                }

                // Kanji edges after any explicit ECI must declare Shift JIS first.
                let queue = &mut kanji_queues[1];

                while queue.front().is_some_and(|entry| entry.start + kanji_window < position) {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    let switched = entry.active != Interpretation::ShiftJis;

                    update_text(
                        &mut best[position][Interpretation::ShiftJis.index()],
                        entry.step,
                        entry.start,
                        entry.active,
                        Mode::Kanji,
                        Interpretation::ShiftJis,
                        switched,
                        usize::from(switched) * eci_bits
                            + kanji_overhead
                            + (position - entry.start) * 13,
                    );
                }
            }
        }

        if position == length {
            break;
        }

        // A GS must end an alphanumeric percent run, or the reader pairs it with the next percent.
        if tables.fnc1
            && position > 0
            && tables.text.as_bytes()[tables.offsets[position - 1]] == 0x1D
            && matches!(tables.text.as_bytes()[tables.offsets[position]], 0x1D | b'%')
        {
            for queues in &mut alnum_queues {
                for queue in queues {
                    queue.clear();
                }
            }
        }

        let default_bits = best[position][Interpretation::Default.index()].map(|step| step.bits);

        for state in Interpretation::ALL {
            let Some(step) = best[position][state.index()] else {
                continue;
            };

            // A default prefix replays any continuation of this state by paying its ECI header later, so the state is not a useful source.
            if state.eci().is_some()
                && default_bits.is_some_and(|bits| step.bits >= bits + eci_bits)
            {
                continue;
            }

            // Kanji mode is the only edge Legacy has over the default interpretation, so without Kanji ahead a default prefix replays it.
            #[cfg(feature = "kanji")]
            if state.is_legacy()
                && !kanji_ahead[position]
                && default_bits.is_some_and(|bits| step.bits >= bits)
            {
                continue;
            }

            let bits = step.bits as isize;
            // A symbol that never declares an ECI cannot switch to an explicit interpretation.
            let can_switch = allow_eci && !state.is_legacy();

            // A start only enters a queue when its mode can extend through the character here.
            // A byte segment kept in an interpretation without an ECI header can only continue a prefix of the same interpretation.
            if state.eci().is_none() {
                #[cfg(feature = "kanji")]
                let byte_ok = if state.is_legacy() {
                    tables.legacy_ok[position]
                } else {
                    tables.latin1_ok[position]
                };
                #[cfg(not(feature = "kanji"))]
                let byte_ok = tables.latin1_ok[position];

                if byte_ok {
                    push_entry(&mut byte_queues[state.index()], QueueEntry {
                        cost: bits - 8 * position as isize,
                        switches: step.switches,
                        segments: step.segments,
                        start: position,
                        coordinate: position,
                        step,
                        active: state,
                    });
                }
            } else if tables.latin1_ok[position] {
                // Declaring ECI 3 from the default interpretation is never cheaper than staying in it.
                let switched = state != Interpretation::Latin1;

                push_entry(&mut byte_queues[Interpretation::Latin1.index()], QueueEntry {
                    cost: bits + (usize::from(switched) * eci_bits) as isize
                        - 8 * position as isize,
                    switches: step.switches + usize::from(switched),
                    segments: step.segments + usize::from(switched),
                    start: position,
                    coordinate: position,
                    step,
                    active: state,
                });
            }

            if can_switch {
                let switched = state != Interpretation::Utf8;
                let coordinate = tables.offsets[position];

                push_entry(&mut byte_queues[Interpretation::Utf8.index()], QueueEntry {
                    cost: bits + (usize::from(switched) * eci_bits) as isize
                        - 8 * coordinate as isize,
                    switches: step.switches + usize::from(switched),
                    segments: step.segments + usize::from(switched),
                    start: position,
                    coordinate,
                    step,
                    active: state,
                });
            }

            #[cfg(feature = "kanji")]
            if can_switch && tables.sjis_ok[position] {
                let switched = state != Interpretation::ShiftJis;
                let coordinate = tables.sjis_prefix[position];

                push_entry(&mut byte_queues[Interpretation::ShiftJis.index()], QueueEntry {
                    cost: bits + (usize::from(switched) * eci_bits) as isize
                        - 8 * coordinate as isize,
                    switches: step.switches + usize::from(switched),
                    segments: step.segments + usize::from(switched),
                    start: position,
                    coordinate,
                    step,
                    active: state,
                });
            }

            if tables.digit[position] {
                push_entry(&mut numeric_queues[state.index()][position % 3], QueueEntry {
                    cost: 3 * bits - 10 * position as isize,
                    switches: step.switches,
                    segments: step.segments,
                    start: position,
                    coordinate: position,
                    step,
                    active: state,
                });
            }

            if tables.alnum_ok[position] {
                let coordinate = tables.alnum_prefix[position];

                push_entry(&mut alnum_queues[state.index()][coordinate & 1], QueueEntry {
                    cost: 2 * bits - 11 * coordinate as isize,
                    switches: step.switches,
                    segments: step.segments,
                    start: position,
                    coordinate,
                    step,
                    active: state,
                });
            }

            #[cfg(feature = "kanji")]
            if tables.kanji_ok[position] {
                if state.is_legacy() {
                    push_entry(&mut kanji_queues[0], QueueEntry {
                        cost: bits - 13 * position as isize,
                        switches: step.switches,
                        segments: step.segments,
                        start: position,
                        coordinate: position,
                        step,
                        active: state,
                    });
                } else if can_switch {
                    // The default interpretation may still meet an ECI later, so its Kanji data declares Shift JIS first.
                    let switched = state != Interpretation::ShiftJis;

                    push_entry(&mut kanji_queues[1], QueueEntry {
                        cost: bits + (usize::from(switched) * eci_bits) as isize
                            - 13 * position as isize,
                        switches: step.switches + usize::from(switched),
                        segments: step.segments + usize::from(switched),
                        start: position,
                        coordinate: position,
                        step,
                        active: state,
                    });
                }
            }
        }

        // A character that a mode cannot represent ends every segment run of that mode.
        if !tables.digit[position] {
            for queues in &mut numeric_queues {
                for queue in queues {
                    queue.clear();
                }
            }
        }

        if !tables.alnum_ok[position] {
            for queues in &mut alnum_queues {
                for queue in queues {
                    queue.clear();
                }
            }
        }

        if !tables.latin1_ok[position] {
            byte_queues[Interpretation::Default.index()].clear();
            byte_queues[Interpretation::Latin1.index()].clear();
        }

        #[cfg(feature = "kanji")]
        {
            if !tables.kanji_ok[position] {
                kanji_queues[0].clear();
                kanji_queues[1].clear();
            }

            if !tables.legacy_ok[position] {
                byte_queues[Interpretation::Legacy.index()].clear();
            }

            if !tables.sjis_ok[position] {
                byte_queues[Interpretation::ShiftJis.index()].clear();
            }
        }
    }

    best
}

#[derive(Clone, Copy)]
struct ByteStep {
    bits:     usize,
    segments: usize,
    previous: usize,
    mode:     Mode,
}

// One queued byte-segmentation start with the end-dependent cost term removed.
#[derive(Clone, Copy)]
struct ByteQueueEntry {
    cost:       isize,
    segments:   usize,
    start:      usize,
    coordinate: usize,
    step:       ByteStep,
}

impl ByteQueueEntry {
    #[inline]
    const fn key(self) -> (isize, usize, usize) {
        (self.cost, self.segments, self.start)
    }
}

#[inline]
fn push_byte_entry(queue: &mut VecDeque<ByteQueueEntry>, entry: ByteQueueEntry) {
    while queue.back().is_some_and(|back| back.key() > entry.key()) {
        queue.pop_back();
    }

    queue.push_back(entry);
}

pub(crate) fn bytes(
    data: &[u8],
    profile: Profile,
    fnc1: bool,
) -> Result<Vec<Segment>, EncodeError> {
    reconstruct_bytes(data, byte_steps(data, profile, fnc1), fnc1)
}

// Returns the fewest bits of every byte prefix, indexed by its length; the costs never decrease along the data.
#[cfg_attr(not(feature = "qr"), allow(dead_code))]
pub(crate) fn byte_costs(data: &[u8], profile: Profile, fnc1: bool) -> Vec<Option<usize>> {
    byte_steps(data, profile, fnc1).iter().map(|step| step.map(|step| step.bits)).collect()
}

// Runs the byte dynamic program, keeping the shortest path to every offset.
fn byte_steps(data: &[u8], profile: Profile, fnc1: bool) -> Vec<Option<ByteStep>> {
    // Each offset stores the shortest complete segmentation of the preceding bytes.
    let mut best = vec![None; data.len() + 1];

    best[0] = Some(ByteStep {
        bits: 0, segments: 0, previous: 0, mode: Mode::Byte
    });

    // Prefix sums of encoded alphanumeric characters; FNC1 doubles a literal percent.
    let mut alnum_prefix = Vec::with_capacity(data.len() + 1);

    alnum_prefix.push(0usize);

    for &byte in data {
        let eligible = alphanumeric_value(byte).is_some() || (fnc1 && byte == 0x1D);
        let encoded = usize::from(eligible) * (1 + usize::from(fnc1 && byte == b'%'))
            + usize::from(!eligible);

        alnum_prefix
            .push(alnum_prefix.last().copied().expect("the prefix starts at zero") + encoded);
    }

    let numeric_overhead = profile.overhead_bits(Mode::Numeric);
    let alnum_overhead = profile.overhead_bits(Mode::Alphanumeric);
    let byte_overhead = profile.overhead_bits(Mode::Byte);

    let numeric_window = max_count(Mode::Numeric, profile);
    let alnum_window = max_count(Mode::Alphanumeric, profile);
    let byte_window = max_count(Mode::Byte, profile);

    // A monotonic queue per mode keeps the cheapest in-range segment start, making each edge O(1) amortized.
    let mut byte_queue: VecDeque<ByteQueueEntry> = VecDeque::new();
    let mut numeric_queues: [VecDeque<ByteQueueEntry>; 3] =
        core::array::from_fn(|_| VecDeque::new());
    let mut alnum_queues: [VecDeque<ByteQueueEntry>; 2] = core::array::from_fn(|_| VecDeque::new());

    for position in 0..=data.len() {
        if position >= 1 {
            while byte_queue.front().is_some_and(|entry| entry.start + byte_window < position) {
                byte_queue.pop_front();
            }

            if let Some(entry) = byte_queue.front().copied() {
                update_byte(
                    &mut best[position],
                    entry.step,
                    entry.start,
                    Mode::Byte,
                    byte_overhead + (position - entry.start) * 8,
                );
            }

            for queue in &mut numeric_queues {
                while queue.front().is_some_and(|entry| entry.start + numeric_window < position) {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    update_byte(
                        &mut best[position],
                        entry.step,
                        entry.start,
                        Mode::Numeric,
                        numeric_overhead + numeric_bits(position - entry.start),
                    );
                }
            }

            let encoded = alnum_prefix[position];

            for queue in &mut alnum_queues {
                while queue.front().is_some_and(|entry| entry.coordinate + alnum_window < encoded) {
                    queue.pop_front();
                }

                if let Some(entry) = queue.front().copied() {
                    update_byte(
                        &mut best[position],
                        entry.step,
                        entry.start,
                        Mode::Alphanumeric,
                        alnum_overhead + alphanumeric_bits(encoded - entry.coordinate),
                    );
                }
            }
        }

        if position == data.len() {
            break;
        }

        let byte = data[position];
        let digit = byte.is_ascii_digit();
        let alnum = alphanumeric_value(byte).is_some() || (fnc1 && byte == 0x1D);

        // Start a new segment before a percent that would combine with the preceding GS.
        if fnc1 && position > 0 && data[position - 1] == 0x1D && matches!(byte, 0x1D | b'%') {
            for queue in &mut alnum_queues {
                queue.clear();
            }
        }

        // A start only enters a queue when its mode can extend through the byte at this position.
        if let Some(step) = best[position] {
            let bits = step.bits as isize;

            push_byte_entry(&mut byte_queue, ByteQueueEntry {
                cost: bits - 8 * position as isize,
                segments: step.segments,
                start: position,
                coordinate: position,
                step,
            });

            if digit {
                push_byte_entry(&mut numeric_queues[position % 3], ByteQueueEntry {
                    cost: 3 * bits - 10 * position as isize,
                    segments: step.segments,
                    start: position,
                    coordinate: position,
                    step,
                });
            }

            if alnum {
                let coordinate = alnum_prefix[position];

                push_byte_entry(&mut alnum_queues[coordinate & 1], ByteQueueEntry {
                    cost: 2 * bits - 11 * coordinate as isize,
                    segments: step.segments,
                    start: position,
                    coordinate,
                    step,
                });
            }
        }

        // A byte that a mode cannot represent ends every segment run of that mode.
        if !digit {
            for queue in &mut numeric_queues {
                queue.clear();
            }
        }

        if !alnum {
            for queue in &mut alnum_queues {
                queue.clear();
            }
        }
    }

    best
}

fn reconstruct_bytes(
    data: &[u8],
    best: Vec<Option<ByteStep>>,
    fnc1: bool,
) -> Result<Vec<Segment>, EncodeError> {
    let mut position = data.len();
    let mut ranges = Vec::new();

    while position != 0 {
        let step = best[position]
            .ok_or(EncodeError::DataTooLong {
                required_bits: None, capacity_bits: 0
            })?;

        ranges.push((step.previous, position, step.mode));
        position = step.previous;
    }

    ranges.reverse();
    ranges
        .into_iter()
        .map(|(start, end, mode)| match mode {
            Mode::Numeric => Segment::numeric(
                core::str::from_utf8(&data[start..end]).expect("numeric data is UTF-8"),
            ),
            Mode::Alphanumeric if fnc1 => Segment::fnc1_alphanumeric(&data[start..end]),
            Mode::Alphanumeric => Segment::alphanumeric(
                core::str::from_utf8(&data[start..end]).expect("alphanumeric data is UTF-8"),
            ),
            Mode::Byte => Ok(Segment::bytes(&data[start..end])),
            Mode::Kanji | Mode::Eci => unreachable!(),
        })
        .collect()
}

fn update_byte(
    slot: &mut Option<ByteStep>,
    prefix: ByteStep,
    previous: usize,
    mode: Mode,
    segment_bits: usize,
) {
    let candidate = ByteStep {
        bits: prefix.bits + segment_bits,
        segments: prefix.segments + 1,
        previous,
        mode,
    };

    if slot.is_none_or(|current| {
        (candidate.bits, candidate.segments, mode_rank(candidate.mode), candidate.previous)
            < (current.bits, current.segments, mode_rank(current.mode), current.previous)
    }) {
        *slot = Some(candidate);
    }
}

#[allow(clippy::too_many_arguments)]
fn update_text(
    slot: &mut Option<TextStep>,
    prefix: TextStep,
    previous_position: usize,
    previous_interpretation: Interpretation,
    mode: Mode,
    interpretation: Interpretation,
    switched: bool,
    edge_bits: usize,
) {
    let candidate = TextStep {
        bits: prefix.bits + edge_bits,
        switches: prefix.switches + usize::from(switched),
        segments: prefix.segments + 1 + usize::from(switched),
        previous_position,
        previous_interpretation,
        mode,
        interpretation,
        switched,
    };

    if slot.is_none_or(|current| {
        (
            candidate.bits,
            candidate.switches,
            candidate.segments,
            mode_rank(candidate.mode),
            candidate.previous_position,
        ) < (
            current.bits,
            current.switches,
            current.segments,
            mode_rank(current.mode),
            current.previous_position,
        )
    }) {
        *slot = Some(candidate);
    }
}

#[inline]
const fn max_count(mode: Mode, profile: Profile) -> usize {
    (1usize << profile.cci_bits(mode)) - 1
}

#[inline]
const fn numeric_bits(count: usize) -> usize {
    count / 3 * 10
        + match count % 3 {
            1 => 4,
            2 => 7,
            _ => 0,
        }
}

#[inline]
const fn alphanumeric_bits(count: usize) -> usize {
    count / 2 * 11 + count % 2 * 6
}

#[cfg(test)]
#[path = "optimizer_tests.rs"]
mod tests;
