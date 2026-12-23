//! Messages from the future: what they say, when they arrive, and how each
//! character is translated out of the stream and goes back into it.
//!
//! No Windows or GPU code lives here.

use crate::stream::{hash, unit};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Message,
    Alert,
    Critical,
}

impl Level {
    /// How long the translation takes, in seconds.
    fn translation(self) -> f64 {
        match self {
            Level::Message => 5.0,
            Level::Alert => 3.5,
            Level::Critical => 2.5,
        }
    }
}

/// Time for the symbols to be caught out of the stream and stop.
pub const CATCH: f64 = 1.2;
/// Time a symbol churns before it locks into a letter.
const CHURN: f64 = 0.6;
/// Time the translated message stays up.
const HOLD: f64 = 30.0;
/// Time for letters to turn back into symbols, and then to drift away.
const UNDO: f64 = 1.2;
const DRIFT: f64 = 1.8;

/// The wait before the first message, and between one and the next.
const FIRST: (f64, f64) = (45.0, 90.0);
const BETWEEN: (f64, f64) = (120.0, 300.0);

/// The longest line, and the most lines, of a message.
pub const LINE: usize = 34;
const LINES: usize = 6;

/// Built in messages, in the same form as a user's own file.
const BUILT_IN: &str = "
TRAVELER 3468: PROCEED TO THE RENDEZVOUS AT 2100 HOURS.
TRAVELER 0115: YOUR HOST HAS A DENTAL APPOINTMENT. KEEP IT.
NEW MISSION. RETRIEVE THE PACKAGE FROM LOCKER 214 BEFORE MONDAY.
MAINTAIN YOUR COVER. ATTEND THE FAMILY DINNER.
THE DIRECTOR COMMENDS YOUR TEAM. THE TIMELINE IS HOLDING.
MEDIC: A PATIENT WILL ARRIVE AT 0340. BE READY.
HISTORIAN UPDATE FOLLOWS. COMMIT IT TO MEMORY.
ENGINEER: THE REPAIR CANNOT WAIT PAST FRIDAY.
REMINDER: PROTOCOL 5 REMAINS IN EFFECT.
STAND BY FOR FURTHER INSTRUCTIONS.
!DO NOT BOARD THE 8:15 TRAIN.
!YOUR COVER MAY BE COMPROMISED. CHANGE YOUR ROUTINE.
!TRAVELER 3326 IS OVERDUE. REPORT ANY CONTACT.
!POWER FAILURE IN SECTOR 4 IN ONE HOUR. PREPARE.
!!ABORT THE MISSION. LEAVE THE BUILDING NOW.
!!PROTOCOL ALPHA. ALL TEAMS CONVERGE IMMEDIATELY.
";

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub level: Level,
    pub words: String,
}

/// Reads one message per line: a leading `!` marks an alert and `!!` a
/// critical one, `|` forces a new line, and `#` starts a comment.
pub fn parse(file: &str) -> Vec<Text> {
    file.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (level, words) = if let Some(rest) = line.strip_prefix("!!") {
                (Level::Critical, rest)
            } else if let Some(rest) = line.strip_prefix('!') {
                (Level::Alert, rest)
            } else {
                (Level::Message, line)
            };
            let words = words.trim();
            (!words.is_empty()).then(|| Text {
                level,
                words: words.to_string(),
            })
        })
        .collect()
}

/// The built in messages, plus any the user has written in
/// `%APPDATA%\CodeGator\CG_Traveler\messages.txt`.
pub fn load() -> Vec<Text> {
    let mut texts = parse(BUILT_IN);
    if let Some(folder) = std::env::var_os("APPDATA") {
        let file = std::path::Path::new(&folder).join(r"CodeGator\CG_Traveler\messages.txt");
        if let Ok(bytes) = std::fs::read(file) {
            texts.extend(parse(&String::from_utf8_lossy(&bytes)));
        }
    }
    texts
}

/// Breaks a message into capitals, in lines no longer than `LINE`.
pub fn wrap(words: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for part in words.split('|') {
        let mut line = String::new();
        for word in part.split_whitespace() {
            // Only plain characters can be drawn.
            let word: Vec<char> = word
                .chars()
                .map(|c| if c.is_ascii_graphic() { c } else { '?' })
                .map(|c| c.to_ascii_uppercase())
                .collect();
            for piece in word.chunks(LINE) {
                if !line.is_empty() && line.len() + 1 + piece.len() > LINE {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.extend(piece);
            }
        }
        lines.push(line);
    }
    lines.truncate(LINES);
    lines
}

/// What one place in a message shows.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Shape {
    /// A number to pick a symbol of the stream with.
    Symbol(u32),
    Letter(char),
    Blank,
}

#[derive(Debug, PartialEq)]
pub struct Place {
    pub column: usize,
    pub line: usize,
    pub shape: Shape,
    /// Seconds spent drifting back into the stream.
    pub drifting: f64,
    /// From 0 to 1.
    pub opacity: f32,
    /// How hard it is being worked on, from 0 to 1.
    pub flare: f32,
}

/// A message on its way through.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub level: Level,
    /// All the same length, each line of text centered within it.
    pub lines: Vec<Vec<char>>,
    /// When each place is translated, from 0 to 1, in the order of `lines`.
    order: Vec<f32>,
    id: u64,
}

impl Message {
    pub fn new(text: &Text, id: u64) -> Self {
        let wrapped = wrap(&text.words);
        let width = wrapped.iter().map(String::len).max().unwrap_or(0);
        let lines: Vec<Vec<char>> = wrapped
            .iter()
            .map(|line| format!("{line:^width$}").chars().collect())
            .collect();
        // Shuffle, so that words emerge a letter or two at a time.
        let count = lines.len() * width;
        let mut places: Vec<usize> = (0..count).collect();
        places.sort_by_key(|&i| hash(id, i as i64, 0, 400));
        let mut order = vec![0.0; count];
        for (rank, place) in places.into_iter().enumerate() {
            order[place] = rank as f32 / (count.max(2) - 1) as f32;
        }
        Self {
            level: text.level,
            lines,
            order,
            id,
        }
    }

    pub fn width(&self) -> usize {
        self.lines.first().map_or(0, Vec::len)
    }

    /// How long after arriving the translation is complete.
    pub fn translated(&self) -> f64 {
        CATCH + CHURN + self.level.translation()
    }

    /// How long after arriving nothing is left.
    pub fn duration(&self) -> f64 {
        self.translated() + HOLD + UNDO + DRIFT
    }

    /// How strongly the stream behind is dimmed, from 0 to 1.
    pub fn backing(&self, age: f64) -> f32 {
        let fading = self.duration() - age;
        (age / CATCH).min(fading / DRIFT).clamp(0.0, 1.0) as f32
    }

    /// Every place in the message, `age` seconds after it arrived.
    pub fn places(&self, age: f64) -> Vec<Place> {
        let width = self.width();
        let undo = self.translated() + HOLD;
        self.order
            .iter()
            .enumerate()
            .map(|(i, &order)| {
                let locks = CATCH + CHURN + self.level.translation() * f64::from(order);
                let unlocks = undo + UNDO * f64::from(order);
                let letter = self.lines[i / width][i % width];
                let symbol = |turn: i64| Shape::Symbol(hash(self.id, i as i64, turn, 401) as u32);
                let (mut shape, mut flare) = (symbol(0), 0.0);
                if age >= unlocks {
                    shape = symbol(1);
                } else if age >= locks {
                    shape = match letter {
                        ' ' => Shape::Blank,
                        c => Shape::Letter(c),
                    };
                    // A short flash as it locks in.
                    flare = (1.0 - (age - locks) / 0.4).max(0.0) as f32;
                } else if age >= locks - CHURN {
                    shape = symbol(2 + (age * 14.0) as i64);
                    flare = 0.6;
                }
                let drifting = (age - unlocks).max(0.0);
                let opacity = (age / (0.5 * CATCH)).min(1.0 - drifting / DRIFT);
                Place {
                    column: i % width,
                    line: i / width,
                    shape,
                    drifting,
                    opacity: opacity.clamp(0.0, 1.0) as f32,
                    flare,
                }
            })
            .collect()
    }
}

/// Sends messages at random times.
pub struct Schedule {
    texts: Vec<Text>,
    seed: u64,
    sent: u64,
    /// When the current or coming message arrives.
    start: f64,
    message: Option<Message>,
    last: usize,
}

fn between((low, high): (f64, f64), roll: u64) -> f64 {
    low + (high - low) * f64::from(unit(roll))
}

impl Schedule {
    pub fn new(texts: Vec<Text>, seed: u64) -> Self {
        Self {
            texts,
            seed,
            sent: 0,
            start: between(FIRST, hash(seed, 0, 0, 402)),
            message: None,
            last: usize::MAX,
        }
    }

    /// The message on screen at this moment and how long it has been there.
    /// Time must not run backwards.
    pub fn at(&mut self, seconds: f64) -> Option<(&Message, f64)> {
        if self.texts.is_empty() || seconds < self.start {
            return None;
        }
        if self
            .message
            .as_ref()
            .is_some_and(|m| seconds >= self.start + m.duration())
        {
            self.message = None;
            self.sent += 1;
            let wait = between(BETWEEN, hash(self.seed, 0, self.sent as i64, 402));
            self.start = seconds + wait;
            return None;
        }
        if self.message.is_none() {
            // Critical ones are rare.
            let roll = unit(hash(self.seed, 1, self.sent as i64, 402));
            let level = match roll {
                r if r < 0.68 => Level::Message,
                r if r < 0.92 => Level::Alert,
                _ => Level::Critical,
            };
            let mut choices: Vec<usize> = (0..self.texts.len())
                .filter(|&i| self.texts[i].level == level && i != self.last)
                .collect();
            if choices.is_empty() {
                choices = (0..self.texts.len()).collect();
            }
            let id = hash(self.seed, 2, self.sent as i64, 402);
            self.last = choices[id as usize % choices.len()];
            self.message = Some(Message::new(&self.texts[self.last], id));
            self.start = seconds;
        }
        let start = self.start;
        self.message.as_ref().map(|m| (m, seconds - start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_levels_and_comments() {
        let texts = parse("\u{feff}# mine\n\nhello\n!  look\n!!run\n!\n");
        let got: Vec<_> = texts.iter().map(|t| (t.level, t.words.as_str())).collect();
        assert_eq!(
            got,
            [
                (Level::Message, "hello"),
                (Level::Alert, "look"),
                (Level::Critical, "run")
            ]
        );
        assert!(parse(BUILT_IN).len() >= 16);
    }

    #[test]
    fn wraps_into_capitals() {
        let lines = wrap("one two three four five six seven eight|nine caf\u{e9}");
        assert_eq!(
            lines,
            ["ONE TWO THREE FOUR FIVE SIX SEVEN", "EIGHT", "NINE CAF?"]
        );
        assert!(wrap(&"x".repeat(500)).iter().all(|l| l.len() <= LINE));
        assert!(wrap(&"x".repeat(500)).len() <= LINES);
    }

    fn read(message: &Message, age: f64) -> String {
        message
            .places(age)
            .iter()
            .map(|p| match p.shape {
                Shape::Letter(c) => c,
                Shape::Blank => ' ',
                Shape::Symbol(_) => '*',
            })
            .collect()
    }

    #[test]
    fn translates_gradually_then_goes_back() {
        let text = &parse("Meet at dawn")[0];
        let message = Message::new(text, 7);
        assert_eq!(read(&message, 0.5), "************");
        let halfway = read(&message, CATCH + CHURN + 2.5);
        let done = halfway.chars().filter(|&c| c != '*').count();
        assert!((4..9).contains(&done), "{halfway}");
        assert_eq!(read(&message, message.translated() + 0.1), "MEET AT DAWN");
        assert_eq!(
            read(&message, message.translated() + HOLD - 0.1),
            "MEET AT DAWN"
        );
        assert_eq!(read(&message, message.duration() - DRIFT), "************");
        assert!(
            message
                .places(message.duration())
                .iter()
                .all(|p| p.opacity < 0.001)
        );
        assert_eq!(message.backing(message.duration()), 0.0);
    }

    #[test]
    fn messages_come_and_go_at_random_times() {
        let mut schedule = Schedule::new(parse(BUILT_IN), 5);
        let mut arrivals = Vec::new();
        let mut showing = false;
        for tenth in 0..36_000 {
            let now = f64::from(tenth) / 10.0;
            let seen = schedule.at(now).is_some();
            if seen && !showing {
                arrivals.push(now);
            }
            showing = seen;
        }
        assert!((FIRST.0..=FIRST.1 + 0.1).contains(&arrivals[0]));
        assert!(arrivals.windows(2).all(|p| p[1] - p[0] > BETWEEN.0 + HOLD));
        assert!((8..25).contains(&arrivals.len()), "{}", arrivals.len());
    }
}
