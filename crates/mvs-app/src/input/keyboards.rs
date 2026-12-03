//! (the port's own) The keyboards' numbers: each physical keyboard a small number for the program's life, in the order
//! of its first key, so Local Play can seat a player on each (`DeviceKind::Keyboard`). The build reads one keyboard.
//!
//! A key no keyboard sent (an injected one: handle 0) is keyboard 0's, and so is the first keyboard pressed: with one
//! keyboard every key is keyboard 0's, as before. A keyboard is told apart by its identity (the window's
//! `keyboard_identity`: its container id, else its device name), so one unplugged and plugged in again (a new
//! handle) keeps its number, and the interfaces of one keyboard share one.

/// The numbers given so far.
#[derive(Debug, Default)]
pub struct Keyboards {
    /// Each raw input handle seen and its number.
    handles: Vec<(isize, usize)>,
    /// Each number's identity (None: none could be read, a number of its own).
    ids: Vec<Option<String>>,
}

impl Keyboards {
    /// The number of the keyboard of raw input handle `handle`; `identity` is asked once per new handle.
    pub fn number(&mut self, handle: isize, identity: impl FnOnce() -> Option<String>) -> usize {
        if handle == 0 {
            return 0;
        }
        if let Some(&(_, n)) = self.handles.iter().find(|(h, _)| *h == handle) {
            return n;
        }
        let id = identity();
        let n = match id.as_ref().and_then(|id| self.ids.iter().position(|i| i.as_ref() == Some(id))) {
            Some(n) => n,
            None => {
                self.ids.push(id);
                self.ids.len() - 1
            }
        };
        self.handles.push((handle, n));
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboards_are_numbered_in_the_order_of_their_first_key() {
        let mut k = Keyboards::default();
        let id = |s: &str| Some(s.to_owned());
        assert_eq!(k.number(0, || unreachable!("no handle: no identity")), 0);
        assert_eq!(k.number(0x51, || id("a")), 0, "the first keyboard pressed is keyboard 0");
        assert_eq!(k.number(0x77, || id("b")), 1);
        assert_eq!(k.number(0x51, || unreachable!("a handle seen is not asked again")), 0);
        assert_eq!(k.number(0, || None), 0, "an injected key is keyboard 0's");
        // a second interface of keyboard b, then b plugged in again under a new handle
        assert_eq!(k.number(0x78, || id("b")), 1);
        assert_eq!(k.number(0x90, || id("b")), 1);
        // two keyboards whose identity cannot be read are two keyboards
        assert_eq!(k.number(0x91, || None), 2);
        assert_eq!(k.number(0x92, || None), 3);
    }
}
