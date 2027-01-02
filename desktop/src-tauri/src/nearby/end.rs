//! How a transfer can end before its time, and how the user hears of it.

use std::io::{self, ErrorKind};

/// What one computer tells the other when it has to stop. Only this byte goes over: words of a stranger are not shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reason {
    Other,
    /// Not enough room for the files.
    Room,
    /// They could not be written.
    Disk,
    /// One of them could not be read any more.
    Source,
    /// One of them did not arrive as it was sent.
    Damaged,
    /// The list of files was not good.
    List,
}

const REASONS: [Reason; 6] = [Reason::Other, Reason::Room, Reason::Disk, Reason::Source, Reason::Damaged, Reason::List];

impl Reason {
    pub fn byte(self) -> u8 {
        REASONS.iter().position(|reason| *reason == self).unwrap_or(0) as u8
    }

    pub fn of_byte(byte: u8) -> Reason {
        REASONS.get(usize::from(byte)).copied().unwrap_or(Reason::Other)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// By the user of this computer.
    Cancelled,
    /// By the user of the other one.
    Withdrawn,
    Refused,
    /// The other computer had to stop.
    Told(Reason),
    /// No connection could be made.
    Unreachable,
    /// It was closed before anything was said: there are too many already.
    Busy,
    Closed,
    Late,
    /// It broke, and did not come back in time.
    GaveUp,
    /// It broke and came back, but the other one has nothing any more that could go on.
    Forgotten,
    /// What came was changed on its way, or is not from UniView.
    Nonsense,
    /// The other one has not the key that it was found with.
    NotIt,
    /// Something went wrong here.
    Own { words: String, tell: Reason },
}

/// What is wrong with a connection.
pub fn broken(error: io::Error) -> End {
    match error.kind() {
        // Windows says the one, and macOS the other.
        ErrorKind::TimedOut | ErrorKind::WouldBlock => End::Late,
        _ => End::Closed,
    }
}

impl End {
    /// The connection is gone, and nobody wanted that.
    pub fn is_break(&self) -> bool {
        matches!(self, End::Closed | End::Late)
    }

    pub fn own(words: impl Into<String>, tell: Reason) -> End {
        End::Own { words: words.into(), tell }
    }

    /// A file could not be written here.
    pub fn of_disk(error: &io::Error, name: &str) -> End {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => End::own("The drive is full. Make some room on it and try again.", Reason::Room),
            ErrorKind::PermissionDenied => End::own(format!("“{name}” could not be written: you may not change this folder. Choose another one for received files."), Reason::Disk),
            ErrorKind::NotFound => End::own(format!("“{name}” could not be written: the folder for received files is not there any more."), Reason::Disk),
            _ => End::own(format!("“{name}” could not be written: {error}"), Reason::Disk),
        }
    }

    /// `name` is that of the other computer.
    pub fn in_words(&self, name: &str, is_sending: bool) -> String {
        match self {
            End::Cancelled => String::new(),
            End::Withdrawn => format!("It was cancelled on “{name}”."),
            End::Refused => format!("“{name}” did not accept it."),
            End::Told(Reason::Room) => format!("There is not enough room on “{name}”."),
            End::Told(Reason::Disk) => format!("“{name}” could not write the files."),
            End::Told(Reason::Source) => format!("“{name}” could not read one of its files any more. Nothing was kept here."),
            End::Told(Reason::Damaged) => "The files did not arrive whole, so they were not kept. Try again.".into(),
            End::Told(Reason::List) => format!("“{name}” cannot take files with these names."),
            End::Told(Reason::Other) => format!("“{name}” had to stop."),
            End::Unreachable => format!("“{name}” could not be reached. It may have left the network, or its firewall does not let UniView through."),
            End::Busy => format!("“{name}” does not take anything right now. Try again in a minute."),
            End::Closed if is_sending => format!("The connection to “{name}” broke. Look at the network of both computers and try again."),
            End::Closed => format!("The connection to “{name}” broke. What had arrived was removed again."),
            End::GaveUp if is_sending => format!("The connection to “{name}” broke and did not come back. If you send the same again within a day, what is there already does not go again."),
            End::GaveUp => format!("The connection to “{name}” broke and did not come back. What has arrived is kept for a day: if the same is sent again, it goes on from there."),
            End::Forgotten => format!("The connection to “{name}” broke, and it cannot go on from there. Send the files again."),
            End::Late => format!("“{name}” did not answer in time."),
            End::Nonsense => format!("What came from “{name}” was damaged or changed on its way, so UniView stopped."),
            End::NotIt => format!("Another computer answered in place of “{name}”. Nothing was sent."),
            End::Own { words, .. } => words.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_go_over_as_a_byte() {
        for reason in REASONS {
            assert_eq!(Reason::of_byte(reason.byte()), reason);
        }
        assert_eq!(Reason::of_byte(200), Reason::Other);
    }
}
