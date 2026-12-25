# Languages

Core, plugin-free language support for VeloRS: English (`en`), Arabic (`ar`)
and Persian (`fa`). The module converts the MIT-licensed
[AMGamer615/PersianChatFixer](https://github.com/AMGamer615/PersianChatFixer)
PHP text engine into native Rust and lives under `src/languages/` as part of
the crate, not as a plugin.

Minecraft Bedrock renders Arabic-script text without shaping: letters stay in
their isolated code points and the visual order comes out backwards. The
engine in this module fixes both problems server-side, exactly like the
original plugin did for PocketMine:

1. **Reshaping** (`shared/reshaper.rs` + `shared/glyphs.rs`): every Arabic or
   Persian letter is mapped to its correct Unicode presentation form
   (isolated, initial, medial or final) based on its joining neighbours, plus
   the lam-alef ligatures (لا لأ لإ لآ).
2. **Reordering** (`shared/reverser.rs` + `shared/tokenizer.rs`): the text is
   reversed into visual order so it reads correctly in the LTR chat box.
   Color codes (`§`), Latin words and phrases, numbers, bracket groups and
   leading symbols (`>`, `[`) are preserved and re-attached correctly.

## Layout

```
src/languages/
├── mod.rs             public API: detect, process_chat, process_sign_line,
│                      process_sign_text
├── config.rs          Language enum + script detection
├── shared/            engine shared by ar and fa
│   ├── color.rs       § color-code utilities
│   ├── glyphs.rs      presentation-form tables + lam-alef ligatures
│   ├── joining.rs     connector / non-connector rules
│   ├── reshaper.rs    contextual glyph selection
│   ├── tokenizer.rs   color-aware tokenization
│   └── reverser.rs    visual-order reversal
├── en/                English: passthrough + Latin classification
│   ├── latin.rs
│   └── messages.rs
├── ar/                Arabic: letters, digits, engine, messages
│   ├── letters.rs
│   ├── engine.rs
│   └── messages.rs
└── fa/                Persian: letters, digits (۰-۹), engine, messages
    ├── letters.rs
    ├── digits.rs
    ├── engine.rs
    └── messages.rs
```

## API

```rust
use velors::languages::{detect, process_chat, process_sign_line, process_sign_text, Language};

let lang: Language = detect("سلام دنیا");   // Language::Fa
let fixed = process_chat("سلام دنیا");       // reshaped + reordered

process_sign_line("متن روی تابلو");          // single sign line
process_sign_text(&lines);                    // wraps lines >14 chars and
                                              // processes all four lines
```

`fa::engine::process_digits` additionally normalizes ASCII and Arabic-Indic
digits to Persian digits before processing. `en`/`ar`/`fa::messages` hold a
consistent set of server-facing strings per language; pass them through
`process_chat` before sending so RTL text displays correctly.

## Wiring into the chat pipeline

The module is self-contained (std only) and compiles once `pub mod languages;`
is declared in `src/lib.rs` (between `jigsaw` and `live48`). To activate it on
the chat path, apply this to `src/server.rs` in `handle_chat`, right after the
`player.chat` plugin-event message is extracted:

```diff
         let message = ev.get("message").and_then(|m| m.as_str())
             .unwrap_or("").to_string();
         if message.trim().is_empty() {
             return;
         }
+        let message = crate::languages::process_chat(&message);
         log_line(format!("[chat] <{}> {}", username, message));
```

and for sign text (wherever sign block-entity text is accepted):

```diff
-    let processed = line.to_string();
+    let processed = crate::languages::process_sign_line(&line);
```

English text passes through unchanged; only messages containing Arabic-script
characters are reshaped and reordered.

## Tests

`cargo test languages` runs 45 unit tests covering reshaping forms, lam-alef
ligatures, ZWNJ handling, mixed Latin/Persian sentences, color-code carry-over,
bracket nesting, numbers, tatweel, Arabic teh-marbuta, language routing and
sign wrapping. Expected outputs were cross-checked against a reference port of
the original PHP engine.

## Attribution

Ported from [AMGamer615/PersianChatFixer](https://github.com/AMGamer615/PersianChatFixer)
(MIT License, Copyright (c) 2025 AMGamer615). Rust conversion for VeloRS by
RohaM <roham2283@gmail.com>.
