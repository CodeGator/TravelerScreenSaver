//! Messages from the future: what they say, when they arrive, and how each
//! character is translated out of the stream and goes back into it.
//!
//! No Windows or GPU code lives here.

use crate::stream::{hash, unit};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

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

/// Time for the stream behind to dim.
pub const CATCH: f64 = 1.2;
/// Time after that before the first letter is in place.
const SETTLE: f64 = 0.6;
/// Time a symbol takes to travel from the stream to its place.
pub const FLIGHT: f64 = 1.3;
/// Time a symbol is marked before it leaves the stream.
pub const LIFT: f64 = 0.35;
/// How far along the flight translation starts, and ends.
const TRANSLATING: f64 = 0.45;
const TRANSLATED: f64 = 0.78;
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
PROTOCOL 1: THE MISSION COMES FIRST.
PROTOCOL 2: NEVER JEOPARDIZE YOUR COVER.
PROTOCOL 2H: LEAVE THE FUTURE IN THE PAST.
PROTOCOL 3: DON'T TAKE A LIFE; DON'T SAVE A LIFE, UNLESS OTHERWISE DIRECTED.
PROTOCOL 4: DO NOT REPRODUCE.
PROTOCOL 5: IN THE ABSENCE OF DIRECTION, MAINTAIN YOUR HOST'S LIFE.
PROTOCOL 6: NO INTER-TEAM OR DEEP WEB COMMUNICATION EXCEPT IN EXTREME EMERGENCIES.
TRAVELER {ID}: PROCEED TO THE RENDEZVOUS AT 2100 HOURS.
TRAVELER {ID}: YOUR HOST HAS A DENTAL APPOINTMENT. KEEP IT.
NEW MISSION. RETRIEVE THE PACKAGE FROM LOCKER 214 BEFORE MONDAY.
MAINTAIN YOUR COVER. ATTEND THE FAMILY DINNER.
THE DIRECTOR COMMENDS YOUR TEAM. THE TIMELINE IS HOLDING.
MEDIC: A PATIENT WILL ARRIVE AT 0340. BE READY.
HISTORIAN UPDATE FOLLOWS. COMMIT IT TO MEMORY.
ENGINEER: THE REPAIR CANNOT WAIT PAST FRIDAY.
REMINDER: PROTOCOL 5 REMAINS IN EFFECT.
T.E.L.L. CONFIRMED //|ELEVATION: {ELEVATION}M //|LAT: {LAT}° N //|LON: {LON}° W
TRAVELER {ID} // TEAM LEADER //|STATUS: ACTIVE
!!TRAVELER 001 // STATUS: ROGUE //|PRIORITY: TERMINATE.
STAND BY FOR FURTHER INSTRUCTIONS.
!DO NOT BOARD THE 8:15 TRAIN.
!YOUR COVER MAY BE COMPROMISED. CHANGE YOUR ROUTINE.
!TRAVELER {ID} IS OVERDUE. REPORT ANY CONTACT.
!POWER FAILURE IN SECTOR 4 IN ONE HOUR. PREPARE.
!!ABORT THE MISSION. LEAVE THE BUILDING NOW.
!!PROTOCOL ALPHA: TOP PRIORITY. DO WHATEVER IT TAKES TO RESOLVE THE ISSUE AT HAND.
!!PROTOCOL EPSILON: THREAT TO ARCHIVE DETECTED. INITIATE BACKUP TRANSPORT PROCEDURES.
!!PROTOCOL OMEGA: THE DIRECTOR WILL NO LONGER BE INTERVENING IN THIS TIMELINE.
!!DIRECTIVE OVERRIDE: SELF-TERMINATE.
!MESSENGER SHUTOFF SCRIPT: ACTIVE. INTERRUPT VISUAL CONTACT AFTER 20 SECONDS.
";

/// How a messenger may close what they have said.
const SIGN_OFFS: [&str; 3] = [
    "MISSION PARAMETERS UPDATED.|END OF MESSAGE",
    "THE GRAND PLAN CONTINUES.|END OF MESSAGE",
    "WELCOME TO THE 21ST",
];
/// The share of messages and alerts that are closed with one.
const SIGNED: f32 = 0.5;

/// Puts fresh numbers in place of `{ID}`, `{ELEVATION}`, `{LAT}` and `{LON}`.
/// Positions are around Seattle, where the show is set.
fn filled(words: &str, roll: u64) -> String {
    let pick = |salt: i64| unit(hash(roll, salt, 0, 403));
    // Traveler 001 is someone in particular, so is never picked.
    let id = 100 + (pick(0) * 9899.0) as u32;
    words
        .replace("{ID}", &format!("{id:04}"))
        .replace("{ELEVATION}", &format!("{}", 2 + (pick(1) * 158.0) as u32))
        .replace("{LAT}", &format!("{:.4}", 47.45 + 0.30 * pick(2)))
        .replace("{LON}", &format!("{:.4}", 122.20 + 0.25 * pick(3)))
}

/// The message as delivered: with its numbers filled in, and sometimes with a sign off, unless it is critical.
fn delivered(text: &Text, roll: u64) -> Text {
    let mut text = text.clone();
    text.words = filled(&text.words, roll);
    if text.level != Level::Critical && unit(roll) < SIGNED {
        let sign_off = SIGN_OFFS[(roll >> 32) as usize % SIGN_OFFS.len()];
        let signed = format!("{}|{sign_off}", text.words);
        if lines(&signed).len() <= LINES {
            text.words = signed;
        }
    }
    text
}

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

/// The messages that come with the screen saver.
pub fn built_in() -> Vec<Text> {
    parse(BUILT_IN)
}

/// Where a list is kept, under the program's name of the time.
fn file_of(program: &str) -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(
        Path::new(&folder)
            .join("CodeGator")
            .join(program)
            .join("messages.txt"),
    )
}

/// Where the user's own list is kept.
fn own_file() -> Option<PathBuf> {
    file_of("TravelerScreenSaver")
}

/// The user's list, or the built in messages if they have not made one or it
/// cannot be read.
pub fn load() -> Vec<Text> {
    own_file()
        .and_then(|file| read_limited(&file).ok())
        .map_or_else(built_in, |bytes| parse(&String::from_utf8_lossy(&bytes)))
}

/// Far more than any list of messages needs.
const LARGEST: u64 = 1 << 20;

/// Reads a whole list, or fails if it is too large to be one.
fn read_limited(file: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(file)?
        .take(LARGEST + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGEST {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

fn read_text(file: &Path) -> std::io::Result<String> {
    String::from_utf8(read_limited(file)?).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "The file is not UTF-8 text.",
        )
    })
}

/// A list that is going to be written back, so it must be read exactly. It is
/// an error if there is one that cannot be.
pub fn load_to_edit() -> std::io::Result<Vec<Text>> {
    match own_file() {
        Some(file) => read_exactly(&file),
        None => Ok(built_in()),
    }
}

fn read_exactly(file: &Path) -> std::io::Result<Vec<Text>> {
    match read_text(file) {
        Ok(words) => Ok(parse(&words)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(built_in()),
        Err(error) => Err(error),
    }
}

/// Moves a list made under an earlier name of the program. Such a list added
/// to the built in messages rather than replacing them.
pub fn carry_over(old_name: &str) -> std::io::Result<()> {
    match (file_of(old_name), own_file()) {
        (Some(old), Some(new)) => carry(&old, &new),
        _ => Ok(()),
    }
}

fn carry(old: &Path, new: &Path) -> std::io::Result<()> {
    if new.try_exists()? || !old.try_exists()? {
        return Ok(());
    }
    let mut texts = built_in();
    texts.extend(parse(&String::from_utf8_lossy(&read_limited(old)?)));
    write_list(new, &texts)?;
    // Kept, but not to be carried over again.
    std::fs::rename(old, old.with_file_name("messages-0.2.0.txt"))
}

/// The first line of a list that was written here.
const HEADER: &str = "# Messages for TravelerScreenSaver.";

/// The comments the user has put in a list, one to a line.
fn comments(file: &str) -> String {
    file.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('#') && *line != HEADER)
        .map(|line| format!("{line}\n"))
        .collect()
}

/// Writes messages in the form that `parse` reads, leaving out empty ones.
/// `notes` are comment lines, which go above them.
fn written(texts: &[Text], notes: &str) -> String {
    let mut file = format!("{HEADER}\n{notes}");
    for text in texts {
        // These would be taken as marks.
        let words = text
            .words
            .trim_matches(|c: char| c.is_whitespace() || c == '|')
            .trim_start_matches(['!', '#', ' ']);
        if words.is_empty() {
            continue;
        }
        file.push_str(match text.level {
            Level::Message => "",
            Level::Alert => "!",
            Level::Critical => "!!",
        });
        file.push_str(words);
        file.push('\n');
    }
    file
}

/// Keeps the user's list. A list that matches the built in one is not kept, so
/// that new built in messages still arrive with later versions.
pub fn save(texts: &[Text]) -> std::io::Result<()> {
    let file = own_file().ok_or(std::io::ErrorKind::NotFound)?;
    write_list(&file, texts)
}

fn write_list(file: &Path, texts: &[Text]) -> std::io::Result<()> {
    if parse(&written(texts, "")) == built_in() {
        return match std::fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    // The user's comments stay, gathered at the top.
    let notes = match read_text(file) {
        Ok(old) => comments(&old),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    replace(file, &written(texts, &notes))
}

/// Writes all of a file or none of it, by putting a new one in its place.
fn replace(file: &Path, contents: &str) -> std::io::Result<()> {
    let new = file.with_extension("tmp");
    let done = std::fs::File::create(&new)
        .and_then(|mut new| {
            new.write_all(contents.as_bytes())?;
            new.sync_all()
        })
        .and_then(|()| std::fs::rename(&new, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

/// Whether all of a message can be shown, whatever numbers it is given.
pub fn fits(words: &str) -> bool {
    // The longest of each number that `filled` can give.
    let longest = words
        .replace("{ID}", "9999")
        .replace("{ELEVATION}", "159")
        .replace("{LAT}", "47.7500")
        .replace("{LON}", "122.4500");
    lines(&longest).len() <= LINES
}

/// Whether every character of a message can be drawn.
pub fn drawable(words: &str) -> bool {
    words
        .chars()
        .all(|c| c.is_whitespace() || c.is_ascii_graphic() || c == '°')
}

/// Breaks a message into capitals, in lines no longer than `LINE`.
pub fn wrap(words: &str) -> Vec<String> {
    let mut lines = lines(words);
    lines.truncate(LINES);
    lines
}

/// Every line of a message, however many there are.
fn lines(words: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for part in words.split('|') {
        let mut line = String::new();
        for word in part.split_whitespace() {
            // Only plain characters can be drawn.
            let word: Vec<char> = word
                .chars()
                .map(|c| {
                    if c.is_ascii_graphic() || c == '°' {
                        c
                    } else {
                        '?'
                    }
                })
                .map(|c| c.to_ascii_uppercase())
                .collect();
            for piece in word.chunks(LINE) {
                if !line.is_empty() && line.chars().count() + 1 + piece.len() > LINE {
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
    lines
}

/// What one place in a message shows.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Shape {
    /// A number to pick a symbol of the stream with.
    Symbol(u32),
    Letter(char),
    Blank,
    /// Still the symbol that was taken from the stream.
    Source,
    /// Nothing has been sent for it yet.
    Waiting,
}

#[derive(Debug, PartialEq)]
pub struct Place {
    pub column: usize,
    pub line: usize,
    pub shape: Shape,
    /// How far it has come from the stream: 0 as it leaves, 1 once it is in
    /// place, and less than 0 while it is still in the stream.
    pub travel: f64,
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
        let width = wrapped
            .iter()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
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

    /// Stays with the message, to tell it from the next.
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn width(&self) -> usize {
        self.lines.first().map_or(0, Vec::len)
    }

    /// How long after arriving the translation is complete.
    pub fn translated(&self) -> f64 {
        CATCH + SETTLE + self.level.translation()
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
                let locks = CATCH + SETTLE + self.level.translation() * f64::from(order);
                let unlocks = undo + UNDO * f64::from(order);
                let letter = self.lines[i / width][i % width];
                let symbol = |turn: i64| Shape::Symbol(hash(self.id, i as i64, turn, 401) as u32);
                let travel = ((age - locks) / FLIGHT + 1.0).min(1.0);
                let mut flare = 0.0;
                let shape = if letter == ' ' {
                    Shape::Blank
                } else if age >= unlocks {
                    symbol(1)
                } else if travel < -LIFT / FLIGHT {
                    Shape::Waiting
                } else if travel < TRANSLATING {
                    flare = 0.5;
                    Shape::Source
                } else if travel < TRANSLATED {
                    flare = 0.7;
                    symbol(2 + (age * 16.0) as i64)
                } else {
                    // A short flash as it lands.
                    flare = (1.0 - (age - locks).max(0.0) / 0.4).max(0.0) as f32;
                    Shape::Letter(letter)
                };
                let drifting = (age - unlocks).max(0.0);
                let opacity = 1.0 - drifting / DRIFT;
                Place {
                    column: i % width,
                    line: i / width,
                    shape,
                    travel,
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
            let roll = hash(self.seed, 3, self.sent as i64, 402);
            let text = delivered(&self.texts[self.last], roll);
            self.message = Some(Message::new(&text, id));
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
    fn built_in_messages_fit_whole() {
        // Even with the longest sign off, nothing is cut short.
        let plain = |words: &str| {
            let spaced = words.replace('|', " ").to_uppercase();
            spaced.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        for text in parse(BUILT_IN) {
            for sign_off in SIGN_OFFS {
                let words = format!("{}|{sign_off}", filled(&text.words, 1));
                assert_eq!(plain(&wrap(&words).join(" ")), plain(&words));
            }
        }
    }

    #[test]
    fn numbers_change_from_one_message_to_the_next() {
        let template = "{ID} {ELEVATION} {LAT} {LON}";
        let (first, second) = (filled(template, 1), filled(template, 2));
        assert_ne!(first, second);
        for roll in 0..500 {
            let text = filled(template, roll);
            let n: Vec<f64> = text.split(' ').map(|n| n.parse().unwrap()).collect();
            assert!((100.0..=9999.0).contains(&n[0]), "{text}");
            assert!((2.0..160.0).contains(&n[1]), "{text}");
            assert!((47.45..=47.75).contains(&n[2]), "{text}");
            assert!((122.20..=122.45).contains(&n[3]), "{text}");
        }
    }

    #[test]
    fn some_messages_are_signed_off() {
        let signed = |line: &str| {
            let text = &parse(line)[0];
            (0..1000)
                .filter(|&i| delivered(text, hash(1, i, 0, 0)) != *text)
                .count()
        };
        assert!((400..600).contains(&signed("hello")));
        assert_eq!(signed("!!run"), 0);
    }

    #[test]
    fn a_saved_list_reads_back() {
        assert_eq!(parse(&written(&built_in(), "")), built_in());
        let text = |level, words: &str| Text {
            level,
            words: words.to_string(),
        };
        let typed = [
            text(Level::Message, "#1 priority|stand by|"),
            text(Level::Alert, "Run"),
            text(Level::Message, "  "),
        ];
        assert_eq!(
            parse(&written(&typed, "")),
            [
                text(Level::Message, "1 priority|stand by"),
                text(Level::Alert, "Run")
            ]
        );
    }

    /// An empty folder of this test's own.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("tss-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn will_not_edit_what_it_cannot_read() {
        let folder = folder("read");
        let file = folder.join("messages.txt");
        assert_eq!(read_exactly(&file).unwrap(), built_in());
        std::fs::write(&file, b"caf\xe9").unwrap();
        assert!(read_exactly(&file).is_err());
        // A folder cannot be read as a file.
        assert!(read_exactly(&folder).is_err());
        std::fs::write(&file, vec![b'x'; LARGEST as usize + 1]).unwrap();
        assert!(read_exactly(&file).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn saving_keeps_the_comments() {
        let folder = folder("save");
        let file = folder.join("messages.txt");
        std::fs::write(&file, "\u{feff}# mine\nHello\n  #Not yet\n").unwrap();
        // Twice, so that the header is not gathered up with them.
        for _ in 0..2 {
            write_list(&file, &parse("!Run")).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("{HEADER}\n# mine\n#Not yet\n!Run\n")
        );
        // Nothing is left beside it.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_save_that_fails_leaves_the_list_alone() {
        let folder = folder("fail");
        let file = folder.join("messages.txt");
        std::fs::write(&file, "Hello\n").unwrap();
        // The new file cannot be made where a folder already is.
        std::fs::create_dir(file.with_extension("tmp")).unwrap();
        assert!(write_list(&file, &parse("!Run")).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Hello\n");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn carries_an_old_list_over_once() {
        let folder = folder("carry");
        let (old, new) = (folder.join("messages.txt"), folder.join("new/messages.txt"));
        std::fs::write(&old, "!Run").unwrap();
        carry(&old, &new).unwrap();
        let texts = read_exactly(&new).unwrap();
        assert_eq!(texts.len(), built_in().len() + 1);
        assert_eq!(texts.last(), parse("!Run").last());
        assert!(!old.exists());
        // Restoring the built in list must not bring the old one back.
        std::fs::remove_file(&new).unwrap();
        carry(&old, &new).unwrap();
        assert!(!new.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn knows_what_cannot_be_shown() {
        assert!(fits("one|two|three|four|five|six"));
        assert!(!fits("one|two|three|four|five|six|seven"));
        // Fits only while the elevation has fewer than three figures.
        let tight = format!("a|b|c|d|e|{} {{ELEVATION}}", "x".repeat(LINE - 3));
        assert!(!fits(&tight));
        assert!(drawable("Lat 47° {LAT}"));
        assert!(!drawable("caf\u{e9}"));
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
                Shape::Symbol(_) | Shape::Source => '*',
                Shape::Waiting => '.',
            })
            .collect()
    }

    #[test]
    fn translates_gradually_then_goes_back() {
        let text = &parse("Meet at dawn")[0];
        let message = Message::new(text, 7);
        assert_eq!(read(&message, 0.1), ".... .. ....");
        assert!(read(&message, 2.0).contains('*'));
        let halfway = read(&message, CATCH + SETTLE + 2.5);
        let done = halfway.chars().filter(|c| c.is_ascii_alphabetic()).count();
        assert!((3..9).contains(&done), "{halfway}");
        assert_eq!(read(&message, message.translated() + 0.1), "MEET AT DAWN");
        assert_eq!(
            read(&message, message.translated() + HOLD - 0.1),
            "MEET AT DAWN"
        );
        assert_eq!(read(&message, message.duration() - DRIFT), "**** ** ****");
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
