//! Route explicit terminal notification requests to the existing bell path.
//! Never retain a message or let a program set app notification text.
#[derive(Default)]
pub(super) enum Notifications {
    #[default]
    Idle,
    Escape,
    Osc,
    Short,
    First,
    Long(usize),
    Body,
    End,
}

impl Notifications {
    pub(super) fn feed(&mut self, bytes: &[u8]) -> bool {
        use Notifications::*;
        const REST: &[u8] = b"77;notify;";
        let mut notify = false;
        for &b in bytes {
            *self = match (&*self, b) {
                (Body, 27) => End,
                (End, b'\\') | (Body, 7) => {
                    notify = true;
                    Idle
                }
                (_, 27) => Escape,
                (Escape | End, b']') => Osc,
                (Osc, b'9') => Short,
                (Short, b';') => First,
                // Skip numbered console commands, including OSC 9;4; progress.
                (First, 32..=255) if !b.is_ascii_digit() => Body,
                (Osc, b'7') => Long(0),
                (Long(i), _) if REST[*i] == b => {
                    if *i + 1 == REST.len() {
                        Body
                    } else {
                        Long(*i + 1)
                    }
                }
                (Body, 0x18 | 0x1a) => Idle,
                (Body, _) => Body,
                _ => Idle,
            };
        }
        notify
    }
}
