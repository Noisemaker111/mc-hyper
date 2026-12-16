//! Pure-Rust, read-only KubeJS Server-Script Recipe Patcher.
//!
//! Structurally parses standard KubeJS recipe DSL calls (`remove`, `shaped`,
//! `shapeless`, `smelting`, `blasting`, `smoking`) from
//! `kubejs/server_scripts/**/*.js` without any JS runtime or hardcoded mod
//! names, and applies them deterministically to [`PackContentRegistry`].
//! Arbitrary JS control flow, helper functions, and dynamic expressions are
//! skipped gracefully and counted in `unparsed_calls`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::content_registry::{PackContentRegistry, RecipeEntry};

/// One structurally parsed KubeJS recipe operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KubeJsOp {
    /// `event.remove({ output: 'ns:item' })`
    RemoveByOutput(String),
    /// `event.remove({ id: 'ns:recipe_id' })`
    RemoveById(String),
    /// `event.remove({ type: 'ns:recipe_type' })`
    RemoveByType(String),
    /// `event.remove({ mod: 'ns' })`
    RemoveByMod(String),
    /// `event.shaped('3x ns:out', ['ABA', ...], { A: 'ns:ing1', B: '#c:ing2' })`
    AddShaped {
        result_item: String,
        result_count: u32,
        ingredients: Vec<String>,
    },
    /// `event.shapeless('ns:out', ['ns:a', 'ns:b'])`
    AddShapeless {
        result_item: String,
        result_count: u32,
        ingredients: Vec<String>,
    },
    /// `event.smelting('ns:out', 'ns:in')` (also `event.blasting` / `event.smoking`)
    AddSmelting {
        result_item: String,
        result_count: u32,
        input: String,
    },
}

/// Summary of applying all KubeJS server scripts under a modpack directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KubeJsApplyReport {
    pub scripts_scanned: usize,
    pub ops_parsed: usize,
    pub recipes_removed: usize,
    pub recipes_added: usize,
    pub unparsed_calls: usize,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone)]
struct ParsedOp {
    op: KubeJsOp,
    cooking_type: Option<&'static str>,
}

// ------------------------------------------------------------ comment stripping

/// Strips JS `//` line comments and `/* ... */` block comments while
/// preserving `'...'`, `"..."`, and `` `...` `` string literals verbatim.
fn strip_js_comments(script_text: &str) -> String {
    let bytes = script_text.as_bytes();
    let len = bytes.len();
    let mut out = Vec::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if b == b'\'' || b == b'"' || b == b'`' {
            let quote = b;
            out.push(quote);
            i += 1;
            while i < len {
                let cur = bytes[i];
                out.push(cur);
                i += 1;
                if cur == b'\\' && i < len {
                    out.push(bytes[i]);
                    i += 1;
                } else if cur == quote {
                    break;
                }
            }
            continue;
        }

        if b == b'/' && i + 1 < len {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                if i < len && bytes[i] == b'\n' {
                    out.push(b'\n');
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                out.push(b' ');
                i += 2;
                while i < len {
                    if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                        i += 2;
                        break;
                    }
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    }
                    i += 1;
                }
                continue;
            }
        }

        out.push(b);
        i += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------------ tokenizer

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    DynamicTemplate,
    Number(f64),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Dot,
    Comma,
    Colon,
    Semi,
    Arrow,
    Punct(char),
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn tokenize_js(clean: &str) -> Vec<Token> {
    let bytes = clean.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        if b == b'\'' || b == b'"' || b == b'`' {
            let quote = b;
            i += 1;
            let mut decoded = Vec::new();
            let mut has_template_expr = false;
            while i < len {
                let cur = bytes[i];
                if cur == b'\\' {
                    i += 1;
                    if i < len {
                        let esc = bytes[i];
                        match esc {
                            b'n' => decoded.push(b'\n'),
                            b'r' => decoded.push(b'\r'),
                            b't' => decoded.push(b'\t'),
                            b'\\' | b'\'' | b'"' | b'`' => decoded.push(esc),
                            _ => decoded.push(esc),
                        }
                        i += 1;
                    }
                    continue;
                }
                if quote == b'`' && cur == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                    has_template_expr = true;
                    i += 2;
                    let mut depth = 1usize;
                    while i < len && depth > 0 {
                        match bytes[i] {
                            b'{' => depth += 1,
                            b'}' => depth -= 1,
                            _ => {}
                        }
                        i += 1;
                    }
                    continue;
                }
                if cur == quote {
                    i += 1;
                    break;
                }
                decoded.push(cur);
                i += 1;
            }
            if has_template_expr {
                tokens.push(Token::DynamicTemplate);
            } else {
                tokens.push(Token::Str(String::from_utf8_lossy(&decoded).into_owned()));
            }
            continue;
        }

        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num = clean[start..i].parse::<f64>().unwrap_or(0.0);
            tokens.push(Token::Number(num));
            continue;
        }

        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            tokens.push(Token::Ident(clean[start..i].to_string()));
            continue;
        }

        if b == b'=' && i + 1 < len && bytes[i + 1] == b'>' {
            tokens.push(Token::Arrow);
            i += 2;
            continue;
        }

        let tok = match b {
            b'(' => Token::LParen,
            b')' => Token::RParen,
            b'[' => Token::LBracket,
            b']' => Token::RBracket,
            b'{' => Token::LBrace,
            b'}' => Token::RBrace,
            b'.' => Token::Dot,
            b',' => Token::Comma,
            b':' => Token::Colon,
            b';' => Token::Semi,
            _ => Token::Punct(b as char),
        };
        tokens.push(tok);
        i += 1;
    }

    tokens
}

// ------------------------------------------------------------ structural helpers

fn find_matching_delim(tokens: &[Token], open_idx: usize, open: &Token, close: &Token) -> usize {
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < tokens.len() {
        if &tokens[i] == open {
            depth += 1;
        } else if &tokens[i] == close {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
        i += 1;
    }
    tokens.len().saturating_sub(1)
}

fn split_top_level_commas(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut start = 0usize;

    for (idx, tok) in tokens.iter().enumerate() {
        match tok {
            Token::LParen => paren += 1,
            Token::RParen => paren = paren.saturating_sub(1),
            Token::LBracket => bracket += 1,
            Token::RBracket => bracket = bracket.saturating_sub(1),
            Token::LBrace => brace += 1,
            Token::RBrace => brace = brace.saturating_sub(1),
            Token::Comma if paren == 0 && bracket == 0 && brace == 0 => {
                parts.push(&tokens[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        parts.push(&tokens[start..]);
    }
    parts
}

fn unwrap_object_entries(tokens: &[Token]) -> Option<Vec<(String, &[Token])>> {
    if tokens.len() < 2 || tokens.first() != Some(&Token::LBrace) || tokens.last() != Some(&Token::RBrace) {
        return None;
    }
    let inner = &tokens[1..tokens.len() - 1];
    let mut entries = Vec::new();
    for part in split_top_level_commas(inner) {
        if part.is_empty() {
            continue;
        }
        let colon_pos = part.iter().position(|t| matches!(t, Token::Colon))?;
        if colon_pos != 1 {
            return None;
        }
        let key = match &part[0] {
            Token::Ident(k) | Token::Str(k) => k.clone(),
            _ => return None,
        };
        entries.push((key, &part[2..]));
    }
    Some(entries)
}

/// Parses `'3x ns:item'` or `'ns:item'` into `(item_id, count)`.
fn split_count_prefix(raw: &str) -> Option<(String, u32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let mut digit_end = 0usize;
    while digit_end < bytes.len() && bytes[digit_end].is_ascii_digit() {
        digit_end += 1;
    }
    if digit_end > 0
        && digit_end < bytes.len()
        && (bytes[digit_end] == b'x' || bytes[digit_end] == b'X')
    {
        let rest = trimmed[digit_end + 1..].trim_start();
        if !rest.is_empty()
            && !rest.chars().any(char::is_whitespace)
            && trimmed[digit_end + 1..].len() > rest.len()
        {
            let count = trimmed[..digit_end].parse::<u32>().ok()?.max(1);
            return Some((rest.to_string(), count));
        }
    }

    if trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    Some((trimmed.to_string(), 1))
}

fn positive_int(n: f64) -> Option<u32> {
    if n.is_finite() && n >= 1.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX) {
        Some(n as u32)
    } else {
        None
    }
}

/// Parses `'ns:item'`, `'3x ns:item'`, `Item.of('ns:item', 3)`,
/// `Ingredient.of(...)`, `Tag.of(...)`, or `{ item/id/tag, count }`.
fn parse_item_expr(tokens: &[Token]) -> Option<(String, u32)> {
    if tokens.is_empty() {
        return None;
    }

    if tokens.len() == 1 {
        if let Token::Str(s) = &tokens[0] {
            return split_count_prefix(s);
        }
        return None;
    }

    if let (Some(Token::Ident(ns)), Some(Token::Dot), Some(Token::Ident(func)), Some(Token::LParen)) =
        (tokens.first(), tokens.get(1), tokens.get(2), tokens.get(3))
        && matches!(ns.as_str(), "Item" | "Ingredient" | "Tag")
        && func == "of"
    {
        let close = find_matching_delim(tokens, 3, &Token::LParen, &Token::RParen);
        if close <= 3 {
            return None;
        }
        // Only allow chained modifier calls like `.withNBT(...)` after `)`.
        let tail = &tokens[close + 1..];
        if !tail.is_empty() && tail.first() != Some(&Token::Dot) {
            return None;
        }
        let args = split_top_level_commas(&tokens[4..close]);
        let arg0 = args.first()?;
        let (mut id, mut count) = parse_item_expr(arg0)?;
        if ns == "Tag" && !id.starts_with('#') {
            id.insert(0, '#');
        }
        if let Some(arg1) = args.get(1)
            && arg1.len() == 1
            && let Token::Number(n) = arg1[0]
            && let Some(parsed) = positive_int(n)
        {
            count = parsed;
        }
        return Some((id, count));
    }

    if tokens.first() == Some(&Token::LBrace) && tokens.last() == Some(&Token::RBrace) {
        let entries = unwrap_object_entries(tokens)?;
        let mut item_id: Option<String> = None;
        let mut count = 1u32;
        for (key, val) in entries {
            match key.as_str() {
                "item" | "id" => {
                    let (id, c) = parse_item_expr(val)?;
                    item_id = Some(id);
                    if count == 1 {
                        count = c;
                    }
                }
                "tag" => {
                    let (mut id, _) = parse_item_expr(val)?;
                    if !id.starts_with('#') {
                        id.insert(0, '#');
                    }
                    item_id = Some(id);
                }
                "count" => {
                    if val.len() == 1
                        && let Token::Number(n) = val[0]
                        && let Some(parsed) = positive_int(n)
                    {
                        count = parsed;
                    }
                }
                _ => {}
            }
        }
        return item_id.map(|id| (id, count));
    }

    None
}

fn parse_item_or_array(tokens: &[Token]) -> Option<Vec<String>> {
    if tokens.len() >= 2 && tokens.first() == Some(&Token::LBracket) && tokens.last() == Some(&Token::RBracket) {
        let inner = &tokens[1..tokens.len() - 1];
        let mut out = Vec::new();
        for part in split_top_level_commas(inner) {
            if part.is_empty() {
                continue;
            }
            let (id, _) = parse_item_expr(part)?;
            out.push(id);
        }
        return (!out.is_empty()).then_some(out);
    }
    let (id, _) = parse_item_expr(tokens)?;
    Some(vec![id])
}

fn parse_string_or_array(tokens: &[Token]) -> Option<Vec<String>> {
    if tokens.len() >= 2 && tokens.first() == Some(&Token::LBracket) && tokens.last() == Some(&Token::RBracket) {
        let inner = &tokens[1..tokens.len() - 1];
        let mut out = Vec::new();
        for part in split_top_level_commas(inner) {
            if part.is_empty() {
                continue;
            }
            if part.len() == 1
                && let Token::Str(s) = &part[0]
                && !s.trim().is_empty()
            {
                out.push(s.trim().to_string());
            } else {
                return None;
            }
        }
        return (!out.is_empty()).then_some(out);
    }
    if tokens.len() == 1
        && let Token::Str(s) = &tokens[0]
        && !s.trim().is_empty()
    {
        return Some(vec![s.trim().to_string()]);
    }
    None
}

fn parse_remove_call(args_tokens: &[Token]) -> Option<Vec<ParsedOp>> {
    let args = split_top_level_commas(args_tokens);
    let obj = args.first()?;
    let entries = unwrap_object_entries(obj)?;
    // Compound filters (e.g. `{ mod: 'a', input: 'b' }`) or unsupported keys
    // must not widen into a whole-mod or whole-type removal.
    if entries.len() != 1 {
        return None;
    }
    let (key, val) = &entries[0];
    let ops = match key.as_str() {
        "output" => parse_item_or_array(val)?
            .into_iter()
            .map(KubeJsOp::RemoveByOutput)
            .collect::<Vec<_>>(),
        "id" => parse_string_or_array(val)?
            .into_iter()
            .map(KubeJsOp::RemoveById)
            .collect::<Vec<_>>(),
        "type" => parse_string_or_array(val)?
            .into_iter()
            .map(KubeJsOp::RemoveByType)
            .collect::<Vec<_>>(),
        "mod" => parse_string_or_array(val)?
            .into_iter()
            .map(KubeJsOp::RemoveByMod)
            .collect::<Vec<_>>(),
        _ => return None,
    };
    Some(
        ops.into_iter()
            .map(|op| ParsedOp {
                op,
                cooking_type: None,
            })
            .collect(),
    )
}

fn parse_shaped_call(args_tokens: &[Token]) -> Option<ParsedOp> {
    let args = split_top_level_commas(args_tokens);
    if args.len() < 3 {
        return None;
    }
    let (result_item, result_count) = parse_item_expr(args[0])?;

    let pattern_tokens = args[1];
    if pattern_tokens.len() < 2
        || pattern_tokens.first() != Some(&Token::LBracket)
        || pattern_tokens.last() != Some(&Token::RBracket)
    {
        return None;
    }
    let mut pattern_rows = Vec::new();
    for row in split_top_level_commas(&pattern_tokens[1..pattern_tokens.len() - 1]) {
        if row.is_empty() {
            continue;
        }
        if row.len() == 1
            && let Token::Str(s) = &row[0]
        {
            pattern_rows.push(s.as_str());
        } else {
            return None;
        }
    }
    if pattern_rows.is_empty() {
        return None;
    }

    let key_entries = unwrap_object_entries(args[2])?;
    if key_entries.is_empty() {
        return None;
    }
    let mut ingredients = Vec::new();
    for (_, val) in key_entries {
        let items = parse_item_or_array(val)?;
        ingredients.extend(items);
    }
    let ingredients = dedup_first_seen(ingredients);
    if ingredients.is_empty() {
        return None;
    }

    Some(ParsedOp {
        op: KubeJsOp::AddShaped {
            result_item,
            result_count,
            ingredients,
        },
        cooking_type: None,
    })
}

fn parse_shapeless_call(args_tokens: &[Token]) -> Option<ParsedOp> {
    let args = split_top_level_commas(args_tokens);
    if args.len() < 2 {
        return None;
    }
    let (result_item, result_count) = parse_item_expr(args[0])?;
    let ingredients = parse_item_or_array(args[1])?;
    if ingredients.is_empty() {
        return None;
    }
    Some(ParsedOp {
        op: KubeJsOp::AddShapeless {
            result_item,
            result_count,
            ingredients,
        },
        cooking_type: None,
    })
}

fn parse_cooking_call(args_tokens: &[Token], cooking_type: &'static str) -> Option<ParsedOp> {
    let args = split_top_level_commas(args_tokens);
    if args.len() < 2 {
        return None;
    }
    let (result_item, result_count) = parse_item_expr(args[0])?;
    let (input, _) = parse_item_expr(args[1])?;
    Some(ParsedOp {
        op: KubeJsOp::AddSmelting {
            result_item,
            result_count,
            input,
        },
        cooking_type: Some(cooking_type),
    })
}

fn dedup_first_seen(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

// ------------------------------------------------------------ call scanner

fn is_control_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "if" | "else"
            | "for"
            | "while"
            | "switch"
            | "catch"
            | "function"
            | "return"
            | "typeof"
            | "new"
            | "await"
            | "throw"
            | "delete"
            | "void"
    )
}

fn is_item_factory(ident: &str) -> bool {
    matches!(ident, "Item" | "Ingredient" | "Fluid" | "Tag")
}

fn consume_chained_method_calls(tokens: &[Token], mut idx: usize) -> usize {
    while idx + 2 < tokens.len()
        && tokens[idx] == Token::Dot
        && matches!(&tokens[idx + 1], Token::Ident(_))
    {
        if tokens.get(idx + 2) == Some(&Token::LParen) {
            let close = find_matching_delim(tokens, idx + 2, &Token::LParen, &Token::RParen);
            idx = close + 1;
        } else {
            idx += 2;
        }
    }
    idx
}

fn is_recipe_event_wrapper(tokens: &[Token], idx: usize) -> Option<(usize, bool)> {
    // `ServerEvents.<kind>(...)`
    if let (
        Some(Token::Ident(obj)),
        Some(Token::Dot),
        Some(Token::Ident(kind)),
        Some(Token::LParen),
    ) = (
        tokens.get(idx),
        tokens.get(idx + 1),
        tokens.get(idx + 2),
        tokens.get(idx + 3),
    ) && obj == "ServerEvents"
    {
        let close = find_matching_delim(tokens, idx + 3, &Token::LParen, &Token::RParen);
        return Some((close, kind == "recipes"));
    }

    // `onEvent('<kind>', ...)`
    if let (Some(Token::Ident(func)), Some(Token::LParen), Some(Token::Str(kind))) =
        (tokens.get(idx), tokens.get(idx + 1), tokens.get(idx + 2))
        && func == "onEvent"
    {
        let close = find_matching_delim(tokens, idx + 1, &Token::LParen, &Token::RParen);
        return Some((close, kind == "recipes"));
    }

    // Non-recipe event namespaces (`PlayerEvents.*`, `BlockEvents.*`, `ItemEvents.*`, etc.)
    if let (
        Some(Token::Ident(obj)),
        Some(Token::Dot),
        Some(Token::Ident(_)),
        Some(Token::LParen),
    ) = (
        tokens.get(idx),
        tokens.get(idx + 1),
        tokens.get(idx + 2),
        tokens.get(idx + 3),
    ) && matches!(
        obj.as_str(),
        "PlayerEvents" | "BlockEvents" | "ItemEvents" | "EntityEvents" | "WorldEvents" | "LootJS"
    ) {
        let close = find_matching_delim(tokens, idx + 3, &Token::LParen, &Token::RParen);
        return Some((close, false));
    }

    None
}

fn scan_tokens(tokens: &[Token], ops: &mut Vec<ParsedOp>, unparsed_calls: &mut usize) {
    let mut i = 0usize;
    while i < tokens.len() {
        // 1. Event registration wrappers (`ServerEvents.recipes`, `onEvent`, etc.)
        if let Some((close, is_recipe_block)) = is_recipe_event_wrapper(tokens, i) {
            if is_recipe_block {
                let open_paren = if tokens.get(i + 1) == Some(&Token::LParen) {
                    i + 1
                } else {
                    i + 3
                };
                if open_paren + 1 < close {
                    scan_tokens(&tokens[open_paren + 1..close], ops, unparsed_calls);
                }
            }
            i = consume_chained_method_calls(tokens, close + 1);
            continue;
        }

        // 2. Method call chain: `<ident> (.<ident>)+ ( ... )`
        if let Some(Token::Ident(root)) = tokens.get(i)
            && !is_control_keyword(root)
            && tokens.get(i + 1) == Some(&Token::Dot)
        {
            let mut j = i + 1;
            let mut segments: Vec<&str> = vec![root.as_str()];
            while j + 1 < tokens.len() && tokens[j] == Token::Dot {
                if let Token::Ident(seg) = &tokens[j + 1] {
                    segments.push(seg.as_str());
                    j += 2;
                } else {
                    break;
                }
            }

            if tokens.get(j) == Some(&Token::LParen) {
                let close = find_matching_delim(tokens, j, &Token::LParen, &Token::RParen);
                let args_tokens = &tokens[j + 1..close];
                let method = *segments.last().unwrap_or(&"");

                if segments.len() == 2 && is_item_factory(root) && method == "of" {
                    i = consume_chained_method_calls(tokens, close + 1);
                    continue;
                }

                if segments.len() == 2 {
                    let parsed = match method {
                        "remove" => parse_remove_call(args_tokens),
                        "shaped" => parse_shaped_call(args_tokens).map(|op| vec![op]),
                        "shapeless" => parse_shapeless_call(args_tokens).map(|op| vec![op]),
                        "smelting" => parse_cooking_call(args_tokens, "minecraft:smelting")
                            .map(|op| vec![op]),
                        "blasting" => parse_cooking_call(args_tokens, "minecraft:blasting")
                            .map(|op| vec![op]),
                        "smoking" => parse_cooking_call(args_tokens, "minecraft:smoking")
                            .map(|op| vec![op]),
                        _ => None,
                    };
                    if let Some(found) = parsed {
                        ops.extend(found);
                        i = consume_chained_method_calls(tokens, close + 1);
                        continue;
                    }
                }

                *unparsed_calls += 1;
                i = consume_chained_method_calls(tokens, close + 1);
                continue;
            }
        }

        // 3. Standalone function call `<ident> ( ... )` (skipping JS control keywords)
        if let (Some(Token::Ident(name)), Some(Token::LParen)) =
            (tokens.get(i), tokens.get(i + 1))
        {
            if is_control_keyword(name) {
                i += 1;
                continue;
            }
            let close = find_matching_delim(tokens, i + 1, &Token::LParen, &Token::RParen);
            *unparsed_calls += 1;
            i = consume_chained_method_calls(tokens, close + 1);
            continue;
        }

        i += 1;
    }
}

fn parse_kubejs_script_internal(script_text: &str) -> (Vec<ParsedOp>, usize) {
    let clean = strip_js_comments(script_text);
    let tokens = tokenize_js(&clean);
    let mut ops = Vec::new();
    let mut unparsed_calls = 0usize;
    scan_tokens(&tokens, &mut ops, &mut unparsed_calls);
    (ops, unparsed_calls)
}

/// Structurally parses standard KubeJS recipe edits from `script_text`.
///
/// Returns `(parsed_ops, unparsed_calls)`. Never panics on arbitrary JS
/// control flow, custom functions, or dynamic expressions.
pub fn parse_kubejs_script(script_text: &str) -> (Vec<KubeJsOp>, usize) {
    let (parsed, unparsed) = parse_kubejs_script_internal(script_text);
    (parsed.into_iter().map(|p| p.op).collect(), unparsed)
}

// ------------------------------------------------------------ pack application

fn collect_js_files_sorted(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_dir() {
            collect_js_files_sorted(root, &path, out);
        } else if meta.file_type().is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
        {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn sanitize_script_stem(path: &Path) -> String {
    let raw = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("script");
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || matches!(lower, '_' | '-' | '.') {
            out.push(lower);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "script".to_string()
    } else {
        out
    }
}

fn next_recipe_id(stem_counters: &mut BTreeMap<String, usize>, stem: &str) -> String {
    let counter = stem_counters.entry(stem.to_string()).or_insert(0);
    let idx = *counter;
    *counter += 1;
    format!("kubejs:{stem}_{idx}")
}

/// Walks `pack_dir/kubejs/server_scripts/` recursively in deterministic sorted
/// path order (read-only) and applies parsed recipe removals and additions to
/// `registry.recipes`.
pub fn apply_kubejs_scripts(
    pack_dir: &Path,
    registry: &mut PackContentRegistry,
) -> Result<KubeJsApplyReport, io::Error> {
    let started = Instant::now();
    let scripts_dir = pack_dir.join("kubejs").join("server_scripts");
    if !scripts_dir.is_dir() {
        return Ok(KubeJsApplyReport {
            elapsed_ms: started.elapsed().as_millis() as u64,
            ..Default::default()
        });
    }

    let mut scripts = Vec::new();
    collect_js_files_sorted(&scripts_dir, &scripts_dir, &mut scripts);
    scripts.sort_by(|a, b| a.0.cmp(&b.0));

    let mut report = KubeJsApplyReport::default();
    let mut stem_counters: BTreeMap<String, usize> = BTreeMap::new();

    for (_, path) in scripts {
        let bytes = fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        report.scripts_scanned += 1;

        let (parsed, unparsed) = parse_kubejs_script_internal(&text);
        report.ops_parsed += parsed.len();
        report.unparsed_calls += unparsed;

        let stem = sanitize_script_stem(&path);

        for ParsedOp { op, cooking_type } in parsed {
            match op {
                KubeJsOp::RemoveByOutput(target) => {
                    let before = registry.recipes.len();
                    registry.recipes.retain(|r| r.result_item != target);
                    report.recipes_removed += before - registry.recipes.len();
                }
                KubeJsOp::RemoveById(target) => {
                    let before = registry.recipes.len();
                    registry.recipes.retain(|r| r.id != target);
                    report.recipes_removed += before - registry.recipes.len();
                }
                KubeJsOp::RemoveByType(target) => {
                    let before = registry.recipes.len();
                    registry.recipes.retain(|r| r.recipe_type != target);
                    report.recipes_removed += before - registry.recipes.len();
                }
                KubeJsOp::RemoveByMod(target_mod) => {
                    let before = registry.recipes.len();
                    registry.recipes.retain(|r| {
                        r.id.split_once(':')
                            .is_none_or(|(ns, _)| ns != target_mod)
                    });
                    report.recipes_removed += before - registry.recipes.len();
                }
                KubeJsOp::AddShaped {
                    result_item,
                    result_count,
                    ingredients,
                } => {
                    let id = next_recipe_id(&mut stem_counters, &stem);
                    registry.recipes.push(RecipeEntry {
                        id,
                        recipe_type: "minecraft:crafting_shaped".to_string(),
                        result_item,
                        result_count: result_count.max(1),
                        ingredient_keys: dedup_first_seen(ingredients),
                    });
                    report.recipes_added += 1;
                }
                KubeJsOp::AddShapeless {
                    result_item,
                    result_count,
                    ingredients,
                } => {
                    let id = next_recipe_id(&mut stem_counters, &stem);
                    registry.recipes.push(RecipeEntry {
                        id,
                        recipe_type: "minecraft:crafting_shapeless".to_string(),
                        result_item,
                        result_count: result_count.max(1),
                        ingredient_keys: dedup_first_seen(ingredients),
                    });
                    report.recipes_added += 1;
                }
                KubeJsOp::AddSmelting {
                    result_item,
                    result_count,
                    input,
                } => {
                    let id = next_recipe_id(&mut stem_counters, &stem);
                    let ingredient_keys = if input.is_empty() {
                        Vec::new()
                    } else {
                        vec![input]
                    };
                    registry.recipes.push(RecipeEntry {
                        id,
                        recipe_type: cooking_type.unwrap_or("minecraft:smelting").to_string(),
                        result_item,
                        result_count: result_count.max(1),
                        ingredient_keys,
                    });
                    report.recipes_added += 1;
                }
            }
        }
    }

    registry.recipes.sort();
    report.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_comments_preserves_strings_and_urls() {
        let src = r#"
            // line comment with 'quote'
            const a = 'minecraft:stone';
            const url = "https://example.com/a//b/*c*/";
            const tpl = `ns://keep /* keep */`;
            /* block
               comment */
            event.remove({ output: "ns:item" }) // trailing
        "#;
        let stripped = strip_js_comments(src);
        assert!(stripped.contains("'minecraft:stone'"));
        assert!(stripped.contains("\"https://example.com/a//b/*c*/\""));
        assert!(stripped.contains("`ns://keep /* keep */`"));
        assert!(!stripped.contains("line comment"));
        assert!(!stripped.contains("block"));
        assert!(!stripped.contains("trailing"));
    }

    #[test]
    fn parses_all_op_variants_and_counts_unparsed() {
        let src = r#"
            ServerEvents.recipes(event => {
                event.remove({ output: Item.of('ns:old_gear', 3) })
                event.remove({ id: "ns:legacy_recipe" })
                event.remove({ type: 'ns:crushing' })
                event.remove({ mod: 'oldmod' })
                event.remove({ mod: 'safe_mod', input: 'ns:x' }) // compound -> unparsed

                event.shaped('3x ns:out', ['ABA', ' B ', 'ABA'], {
                    A: 'ns:ing1',
                    B: '#c:ing2'
                }).id('ns:custom_override')

                event.shapeless(Item.of('ns:dust', 2), ['ns:a', 'ns:b'])
                event.smelting('ns:bar', 'ns:ore', 0.7, 200)
                event.blasting('2x ns:bar', '#c:ores/ns')
                event.smoking('ns:toast', 'minecraft:bread')

                if (true) {
                    customUnknownHelper(event, 123);
                }
            })

            ServerEvents.tags('item', event => {
                event.remove('c:ingots', 'ns:ignored_tag_remove')
            })
        "#;

        let (ops, unparsed) = parse_kubejs_script(src);
        assert_eq!(unparsed, 2);
        assert_eq!(
            ops,
            vec![
                KubeJsOp::RemoveByOutput("ns:old_gear".into()),
                KubeJsOp::RemoveById("ns:legacy_recipe".into()),
                KubeJsOp::RemoveByType("ns:crushing".into()),
                KubeJsOp::RemoveByMod("oldmod".into()),
                KubeJsOp::AddShaped {
                    result_item: "ns:out".into(),
                    result_count: 3,
                    ingredients: vec!["ns:ing1".into(), "#c:ing2".into()],
                },
                KubeJsOp::AddShapeless {
                    result_item: "ns:dust".into(),
                    result_count: 2,
                    ingredients: vec!["ns:a".into(), "ns:b".into()],
                },
                KubeJsOp::AddSmelting {
                    result_item: "ns:bar".into(),
                    result_count: 1,
                    input: "ns:ore".into(),
                },
                KubeJsOp::AddSmelting {
                    result_item: "ns:bar".into(),
                    result_count: 2,
                    input: "#c:ores/ns".into(),
                },
                KubeJsOp::AddSmelting {
                    result_item: "ns:toast".into(),
                    result_count: 1,
                    input: "minecraft:bread".into(),
                },
            ]
        );
    }

    #[test]
    fn malformed_and_dynamic_inputs_never_panic() {
        let weird = "/* unclosed comment 'abc\n";
        let (ops, unparsed) = parse_kubejs_script(weird);
        assert!(ops.is_empty());
        assert_eq!(unparsed, 0);

        let dynamic = r#"
            ServerEvents.recipes(e => {
                for (const item of ['a:b', 'c:d']) {
                    e.remove({ output: item })
                    e.shaped(`ns:${item}`, ['AA'], { A: item })
                }
            })
        "#;
        let (ops2, unparsed2) = parse_kubejs_script(dynamic);
        assert!(ops2.is_empty());
        assert_eq!(unparsed2, 2);
    }
}
