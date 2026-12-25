use super::*;

#[test]
fn text_within_the_limit_comes_back_whole() {
    assert_eq!(cap("hello", 5), ("hello".to_string(), false));
    assert_eq!(cap("", 4), (String::new(), false));
}

#[test]
fn text_over_the_limit_keeps_its_start_and_its_end() {
    let (kept, cut) = cap("0123456789", 4);
    assert!(cut);
    assert_eq!(kept, format!("01{CUT_MARKER}89"));
}

#[test]
fn one_byte_over_the_limit_is_cut() {
    let (kept, cut) = cap("abcde", 4);
    assert!(cut);
    assert_eq!(kept, format!("ab{CUT_MARKER}de"));
}

#[test]
fn an_odd_limit_keeps_exactly_that_many_bytes() {
    assert_eq!(read_capped("abcde".as_bytes(), 5), "abcde");
    assert_eq!(cap("abcdef", 5), (format!("abc{CUT_MARKER}ef"), true));
}

#[test]
fn a_limit_of_one_or_none_keeps_no_more_than_that() {
    let flood = vec![b'x'; 1000];
    assert_eq!(read_capped(flood.as_slice(), 1), format!("x{CUT_MARKER}"));
    assert_eq!(read_capped(flood.as_slice(), 0), CUT_MARKER);
    assert_eq!(read_capped("".as_bytes(), 0), "");
}

#[test]
fn bytes_pushed_in_parts_give_the_same_text_as_one_push() {
    let text = "the quick brown fox jumps over the lazy dog";
    let mut parts = Bounded::new(10);
    for piece in text.as_bytes().chunks(3) {
        parts.push(piece);
    }
    assert_eq!(parts.finish(), cap(text, 10));
}

#[test]
fn a_character_split_by_the_cut_does_not_break_the_text() {
    // Each of these characters takes three bytes, so the cut lands inside one.
    let text = "\u{20AC}".repeat(8);
    let (kept, cut) = cap(&text, 8);
    assert!(cut);
    assert!(kept.contains(CUT_MARKER));
    assert!(kept.starts_with('\u{20AC}'));
    assert!(kept.ends_with('\u{20AC}'));
}

#[test]
fn a_stream_is_read_to_its_end_and_held_to_the_limit() {
    let source = vec![b'x'; CAPTURE_MAX_BYTES * 3];
    let kept = read_capped(source.as_slice(), CAPTURE_MAX_BYTES);
    assert_eq!(kept.len(), CAPTURE_MAX_BYTES + CUT_MARKER.len());
    assert!(kept.contains(CUT_MARKER));
}

#[test]
fn a_short_stream_comes_back_whole() {
    assert_eq!(
        read_capped("exit 0\n".as_bytes(), CAPTURE_MAX_BYTES),
        "exit 0\n"
    );
}
