use crate::languages::config::{detect, Language};
use crate::languages::{process_chat, process_sign_text};
use crate::languages::shared::reshaper;
use crate::languages::shared::tokenizer;
use crate::languages::fa::digits;

#[test]
fn case_fa_salam() {
    assert_eq!(process_chat("\u{0633}\u{0644}\u{0627}\u{0645}"), "\u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_hello_world() {
    assert_eq!(process_chat("\u{0633}\u{0644}\u{0627}\u{0645} \u{062f}\u{0646}\u{06cc}\u{0627}"), "\u{fe8e}\u{fbff}\u{fee7}\u{fea9} \u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_sentence() {
    assert_eq!(process_chat("\u{0627}\u{06cc}\u{0646} \u{06cc}\u{06a9} \u{0645}\u{062a}\u{0646} \u{0641}\u{0627}\u{0631}\u{0633}\u{06cc} \u{0627}\u{0633}\u{062a}"), "\u{fe96}\u{feb3}\u{fe8d} \u{fbfd}\u{feb3}\u{fead}\u{fe8e}\u{fed3} \u{fee6}\u{fe98}\u{fee3} \u{fb8f}\u{fbfe} \u{fee6}\u{fbfe}\u{fe8d}");
}

#[test]
fn case_fa_lam_alef_isolated() {
    assert_eq!(process_chat("\u{0644}\u{0627}"), "\u{fefb}");
}

#[test]
fn case_fa_lam_alef_connected() {
    assert_eq!(process_chat("\u{0628}\u{0644}\u{0627}"), "\u{fefc}\u{fe91}");
}

#[test]
fn case_fa_lam_alef_sentence() {
    assert_eq!(process_chat("\u{06a9}\u{0627}\u{0631}\u{200c}\u{0647}\u{0627} \u{062a}\u{0645}\u{0627}\u{0645}"), "\u{fee1}\u{fe8e}\u{fee4}\u{fe97} \u{fe8e}\u{feeb}\u{200c}\u{fead}\u{fe8e}\u{fb90}");
}

#[test]
fn case_fa_hamza_alef() {
    assert_eq!(process_chat("\u{0644}\u{0623}\u{0648}\u{0644}"), "\u{fedd}\u{feed}\u{fef7}");
}

#[test]
fn case_fa_mixed_latin() {
    assert_eq!(process_chat("\u{0633}\u{0644}\u{0627}\u{0645} test 123 \u{062f}\u{0646}\u{06cc}\u{0627}"), "\u{fe8e}\u{fbff}\u{fee7}\u{fea9} test 123 \u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_mixed_phrase() {
    assert_eq!(process_chat("\u{0628}\u{0627}\u{0632}\u{06cc} VeloRS \u{0633}\u{0631}\u{0648}\u{0631} \u{0627}\u{0633}\u{062a}"), "\u{fe96}\u{feb3}\u{fe8d} \u{fead}\u{feed}\u{feae}\u{feb3} VeloRS \u{fbfc}\u{feaf}\u{fe8e}\u{fe91}");
}

#[test]
fn case_fa_numbers() {
    assert_eq!(process_chat("\u{0642}\u{06cc}\u{0645}\u{062a} 456 \u{0627}\u{0633}\u{062a}"), "\u{fe96}\u{feb3}\u{fe8d} 456 \u{fe96}\u{fee4}\u{fbff}\u{fed7}");
}

#[test]
fn case_fa_pure_number() {
    assert_eq!(process_chat("12345"), "12345");
}

#[test]
fn case_fa_bracket() {
    assert_eq!(process_chat("(\u{0633}\u{0644}\u{0627}\u{0645})"), "(\u{fee1}\u{fefc}\u{feb3})");
}

#[test]
fn case_fa_bracket_mixed() {
    assert_eq!(process_chat("\u{062a}\u{0633}\u{062a} (hello world) \u{067e}\u{0627}\u{06cc}\u{0627}\u{0646}"), "\u{fee5}\u{fe8e}\u{fbfe}\u{fe8e}\u{fb58} (hello world) \u{fe96}\u{feb4}\u{fe97}");
}

#[test]
fn case_fa_color() {
    assert_eq!(process_chat("\u{00a7}a\u{0633}\u{0644}\u{0627}\u{0645} \u{062f}\u{0646}\u{06cc}\u{0627}"), "\u{00a7}a\u{fe8e}\u{fbff}\u{fee7}\u{fea9} \u{00a7}a\u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_color_two() {
    assert_eq!(process_chat("\u{00a7}a\u{0633}\u{0644}\u{0627}\u{0645} \u{00a7}c\u{062f}\u{0646}\u{06cc}\u{0627}"), "\u{00a7}c\u{fe8e}\u{fbff}\u{fee7}\u{fea9} \u{00a7}a\u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_leader_symbols() {
    assert_eq!(process_chat(">>[\u{0633}\u{0644}\u{0627}\u{0645}]"), ">>[]\u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_latin_punct() {
    assert_eq!(process_chat("\u{0633}\u{0644}\u{0627}\u{0645} hi!"), "!hi \u{fee1}\u{fefc}\u{feb3}");
}

#[test]
fn case_fa_zwnj() {
    assert_eq!(process_chat("\u{0645}\u{06cc}\u{200c}\u{0631}\u{0648}\u{0645}"), "\u{fee1}\u{feed}\u{fead}\u{200c}\u{fbfd}\u{fee3}");
}

#[test]
fn case_fa_kaf_yeh() {
    assert_eq!(process_chat("\u{0645}\u{06cc}\u{06a9}\u{0631}\u{0648} \u{06a9}\u{062a}\u{0627}\u{0628}"), "\u{fe8f}\u{fe8e}\u{fe98}\u{fb90} \u{feed}\u{feae}\u{fb91}\u{fbff}\u{fee3}");
}

#[test]
fn case_fa_letter_chain() {
    assert_eq!(process_chat("\u{0628}\u{0628}\u{0628}\u{0628}\u{0628}"), "\u{fe90}\u{fe92}\u{fe92}\u{fe92}\u{fe91}");
}

#[test]
fn case_fa_nonconnector_chain() {
    assert_eq!(process_chat("\u{062f}\u{0631}\u{062f} \u{0628}\u{0631}\u{062f}\u{0631}"), "\u{fead}\u{fea9}\u{feae}\u{fe91} \u{fea9}\u{fead}\u{fea9}");
}

#[test]
fn case_fa_all_letters() {
    assert_eq!(process_chat("\u{0627}\u{0622}\u{0628}\u{067e}\u{062a}\u{062b}\u{062c}\u{0686}\u{062d}\u{062e}\u{062f}\u{0630}\u{0631}\u{0632}\u{0698}\u{0633}\u{0634}\u{0635}\u{0636}\u{0637}\u{0638}\u{0639}\u{063a}\u{0641}\u{0642}\u{06a9}\u{06af}\u{0644}\u{0645}\u{0646}\u{0648}\u{0647}\u{06cc}\u{0626}\u{0621}"), "\u{fe80}\u{fe8c}\u{fbff}\u{feeb}\u{feee}\u{fee8}\u{fee4}\u{fee0}\u{fb95}\u{fb91}\u{fed8}\u{fed4}\u{fed0}\u{fecc}\u{fec8}\u{fec4}\u{fec0}\u{febc}\u{feb8}\u{feb3}\u{fb8a}\u{feaf}\u{fead}\u{feab}\u{feaa}\u{fea8}\u{fea4}\u{fb7d}\u{fea0}\u{fe9c}\u{fe98}\u{fb59}\u{fe91}\u{fe81}\u{fe8d}");
}

#[test]
fn case_fa_with_english_word() {
    assert_eq!(process_chat("\u{82f1}\u{6587} test"), "\u{82f1}\u{6587} test");
}

#[test]
fn case_fa_question() {
    assert_eq!(process_chat("\u{062d}\u{0627}\u{0644}\u{062a} \u{0686}\u{0637}\u{0648}\u{0631}\u{0647}\u{061f}"), "\u{061f}\u{fee9}\u{fead}\u{feee}\u{fec4}\u{fb7c} \u{fe96}\u{fedf}\u{fe8e}\u{fea3}");
}

#[test]
fn case_fa_punct_end() {
    assert_eq!(process_chat("\u{062e}\u{0648}\u{0628}\u{0645}\u{060c} \u{0645}\u{0631}\u{0633}\u{06cc}!"), "!\u{fbfd}\u{feb3}\u{feae}\u{fee3} \u{060c}\u{fee2}\u{fe91}\u{feee}\u{fea7}");
}

#[test]
fn case_ar_salam() {
    assert_eq!(process_chat("\u{0627}\u{0644}\u{0633}\u{0644}\u{0627}\u{0645} \u{0639}\u{0644}\u{064a}\u{0643}\u{0645}"), "\u{fee1}\u{0643}\u{fef2}\u{fee0}\u{fecb} \u{fee1}\u{fefc}\u{feb4}\u{fedf}\u{fe8d}");
}

#[test]
fn case_ar_kitab() {
    assert_eq!(process_chat("\u{0643}\u{062a}\u{0627}\u{0628} \u{0643}\u{0628}\u{064a}\u{0631}"), "\u{feae}\u{fef4}\u{fe91}\u{0643} \u{fe8f}\u{fe8e}\u{fe97}\u{0643}");
}

#[test]
fn case_ar_teh_marbuta() {
    assert_eq!(process_chat("\u{0645}\u{062f}\u{0631}\u{0633}\u{0629}"), "\u{fe94}\u{feb3}\u{fead}\u{feaa}\u{fee3}");
}

#[test]
fn case_en_plain() {
    assert_eq!(process_chat("hello world"), "hello world");
}

#[test]
fn case_en_punct() {
    assert_eq!(process_chat("hello, world!"), "hello, world!");
}

#[test]
fn case_en_number() {
    assert_eq!(process_chat("12345"), "12345");
}

#[test]
fn case_mixed_color_latin() {
    assert_eq!(process_chat("\u{00a7}aServer \u{00a7}7running"), "\u{00a7}aServer \u{00a7}7running");
}

#[test]
fn case_fa_empty_like() {
    assert_eq!(process_chat("   "), "   ");
}

#[test]
fn case_fa_tatweel() {
    assert_eq!(process_chat("\u{0633}\u{0644}\u{0640}\u{0627}\u{0645}"), "\u{fee1}\u{fe8d}\u{0640}\u{fede}\u{feb3}");
}

#[test]
fn case_fa_word_punct() {
    assert_eq!(process_chat("\u{0648}\u{064e}\u{06cc}"), "\u{fbfc}\u{064e}\u{feed}");
}

#[test]
fn detect_routes_persian() {
    assert_eq!(detect("\u{0633}\u{0644}\u{0627}\u{0645} \u{062f}\u{0646}\u{06cc}\u{0627}"), Language::Fa);
}

#[test]
fn detect_routes_arabic() {
    assert_eq!(detect("\u{0627}\u{0644}\u{0633}\u{0644}\u{0627}\u{0645} \u{0639}\u{0644}\u{064a}\u{0643}\u{0645}"), Language::Ar);
}

#[test]
fn detect_routes_english() {
    assert_eq!(detect("hello world 123"), Language::En);
}

#[test]
fn reshaper_ligature_chain() {
    assert_eq!(reshaper::reshape("\u{0628}\u{0644}\u{0627}"), "\u{fe91}\u{fefc}");
}

#[test]
fn reshaper_right_joined_nonconnectors() {
    assert_eq!(reshaper::reshape("\u{062f}\u{0631}\u{062f}"), "\u{fea9}\u{fead}\u{fea9}");
}

#[test]
fn tokenizer_keeps_stray_bracket() {
    assert_eq!(tokenizer::tokenize("a("), vec![ "a".to_string(), "(".to_string() ]);
}

#[test]
fn persian_digit_value_roundtrip() {
    assert_eq!(digits::digit_value('\u{06f4}'), Some(4));
    assert_eq!(digits::digit_value('4'), Some(4));
    assert_eq!(digits::to_persian_digits("14"), "\u{06f1}\u{06f4}");
}

#[test]
fn sign_text_wraps_and_processes() {
    let long = String::from("\u{0633}\u{0644}\u{0627}\u{0645} \u{062f}\u{0648}\u{0633}\u{062a} \u{0639}\u{0632}\u{06cc}\u{0632} \u{062e}\u{0648}\u{0628} \u{0628}\u{0627}\u{0634}\u{06cc}");
    let lines = [long, String::new(), String::new(), String::new()];
    let out = process_sign_text(&lines);
    assert!(out[0].chars().count() <= 14);
    assert!(out[1].chars().count() <= 14);
}

#[test]
fn english_passthrough() {
    assert_eq!(process_chat("Hello, World! 123"), "Hello, World! 123");
}

#[test]
fn empty_input_untouched() {
    assert_eq!(process_chat(""), "");
}
