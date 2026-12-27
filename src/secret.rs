//! A password held in memory.

use zeroize::Zeroizing;

/// Room for the longest password the prompt accepts, with every character
/// at its widest, so typing one never moves the buffer.
const INPUT_CAPACITY_BYTES: usize = crate::app::PASSWORD_MAX_CHARS * char::MAX.len_utf8();

/// A full buffer is replaced by one this many times its size.
const GROWTH_FACTOR: usize = 2;

/// A password typed in the TUI. Its bytes are overwritten when the value is
/// dropped and `{:?}` never prints them. `as_str` is the one way to read it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// An empty buffer for the password prompt to type into.
    pub fn for_input() -> Self {
        Self(Zeroizing::new(String::with_capacity(INPUT_CAPACITY_BYTES)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Length in characters.
    pub fn char_count(&self) -> usize {
        self.0.chars().count()
    }

    /// Append one character. A full buffer is copied to a larger one and
    /// the old one is overwritten, so no copy is left behind.
    pub fn push(&mut self, c: char) {
        if self.0.len() + c.len_utf8() > self.0.capacity() {
            let grown_capacity = (self.0.capacity() * GROWTH_FACTOR).max(INPUT_CAPACITY_BYTES);
            let mut grown = String::with_capacity(grown_capacity);
            grown.push_str(&self.0);
            *self = Self(Zeroizing::new(grown));
        }
        self.0.push(c);
    }

    pub fn pop(&mut self) -> Option<char> {
        self.0.pop()
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self(Zeroizing::new(value.to_string()))
    }
}

impl PartialEq<&str> for Secret {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

// Hand-written so a stray `{:?}` can never print the password. Shows
// whether one has been entered, never what it is.
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("len", &self.char_count())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeroize::Zeroize;

    const PASSWORD: &str = "hunter2";
    /// The widest character there is.
    const WIDE_CHAR: char = '\u{1F512}';

    /// Compiles only for a type that wipes itself when dropped.
    fn wipes_on_drop<T: zeroize::ZeroizeOnDrop>(_: &T) {}

    #[test]
    fn the_buffer_is_of_a_type_that_wipes_itself_on_drop() {
        let secret = Secret::from(PASSWORD);
        wipes_on_drop(&secret.0);
    }

    #[test]
    fn debug_shows_the_length_and_never_the_password() {
        let secret = Secret::from(PASSWORD);
        let shown = format!("{secret:?}");
        assert!(!shown.contains(PASSWORD), "got: {shown}");
        assert!(shown.contains(&PASSWORD.len().to_string()), "got: {shown}");
    }

    #[test]
    fn typing_within_the_prompt_limit_never_moves_the_buffer() {
        let mut secret = Secret::for_input();
        let start = secret.as_str().as_ptr();
        for _ in 0..crate::app::PASSWORD_MAX_CHARS {
            secret.push(WIDE_CHAR);
        }
        assert_eq!(secret.as_str().as_ptr(), start);
        assert_eq!(secret.char_count(), crate::app::PASSWORD_MAX_CHARS);
        assert_eq!(secret.len(), INPUT_CAPACITY_BYTES);
    }

    #[test]
    fn a_full_buffer_grows_and_keeps_what_was_typed() {
        let mut secret = Secret::from("ab");
        for c in "cdefgh".chars() {
            secret.push(c);
        }
        assert_eq!(secret.as_str(), "abcdefgh");
    }

    #[test]
    fn pop_removes_the_last_character() {
        let mut secret = Secret::from("ab");
        assert_eq!(secret.pop(), Some('b'));
        assert_eq!(secret.as_str(), "a");
        assert_eq!(secret.pop(), Some('a'));
        assert_eq!(secret.pop(), None);
        assert!(secret.is_empty());
    }

    #[test]
    fn a_clone_equals_the_original_and_lives_in_its_own_buffer() {
        let secret = Secret::from(PASSWORD);
        let copy = secret.clone();
        assert_eq!(copy, secret);
        assert_ne!(copy.as_str().as_ptr(), secret.as_str().as_ptr());
    }

    #[test]
    fn a_secret_built_from_a_string_keeps_that_buffer() {
        let typed = PASSWORD.to_string();
        let buffer = typed.as_ptr();
        let secret = Secret::from(typed);
        assert_eq!(secret.as_str().as_ptr(), buffer);
    }

    #[test]
    fn wiping_clears_the_typed_bytes_and_the_room_behind_them() {
        // The same wipe runs when a `Secret` is dropped. Run by hand here,
        // the buffer is still there to read afterwards.
        let mut secret = Secret::for_input();
        for c in PASSWORD.chars() {
            secret.push(c);
        }
        secret.pop();
        secret.0.zeroize();
        assert!(secret.is_empty());
        // SAFETY: only bytes are written, and they are read back as bytes.
        let buffer = unsafe { secret.0.as_mut_vec() };
        let behind = &buffer.spare_capacity_mut()[..PASSWORD.len()];
        for byte in behind {
            // SAFETY: the wipe has just written every byte of the buffer.
            assert_eq!(unsafe { byte.assume_init() }, 0);
        }
    }
}
