use crate::ast::*;
use crate::lexer::{Token, TokenKind, tokenize};

pub fn parse(src: &str) -> Result<SpecFile, String> {
    let tokens = tokenize(src)?;
    let mut p = Parser { tokens, pos: 0 };
    p.parse_file()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_n(&self, n: usize) -> &Token {
        let idx = (self.pos + n).min(self.tokens.len() - 1);
        &self.tokens[idx]
    }

    fn bump(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Eof)
    }

    fn is_ident(&self, kw: &str) -> bool {
        matches!(&self.peek().kind, TokenKind::Ident(s) if s == kw)
    }

    fn expect_kind(&mut self, expected: TokenKind) -> Result<Token, String> {
        let tok = self.peek().clone();
        if tok.kind == expected {
            Ok(self.bump())
        } else {
            Err(format!(
                "Expected {:?}, found '{}' at {}:{}",
                expected, tok.lexeme, tok.span.line, tok.span.col
            ))
        }
    }

    fn expect_ident(&mut self) -> Result<(String, Span), String> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(s) => {
                self.bump();
                Ok((s, tok.span))
            }
            _ => Err(format!(
                "Expected identifier, found '{}' at {}:{}",
                tok.lexeme, tok.span.line, tok.span.col
            )),
        }
    }

    fn expect_kw(&mut self, kw: &str) -> Result<Span, String> {
        let (s, span) = self.expect_ident()?;
        if s == kw {
            Ok(span)
        } else {
            Err(format!(
                "Expected '{}', found '{}' at {}:{}",
                kw, s, span.line, span.col
            ))
        }
    }

    fn parse_file(&mut self) -> Result<SpecFile, String> {
        let mut items = Vec::new();
        while !self.at_eof() {
            let mut wire_attr: Option<(WireCase, Span)> = None;
            while self.peek().kind == TokenKind::Hash {
                let (wc, attr_span) = self.parse_container_wire_attr()?;
                if wire_attr.is_some() {
                    return Err(format!(
                        "Duplicate #[wire(...)] attribute at {}:{}",
                        attr_span.line, attr_span.col
                    ));
                }
                wire_attr = Some((wc, attr_span));
            }

            if self.is_ident("type") {
                items.push(self.parse_type_or_alias(wire_attr)?);
            } else if let Some((_, attr_span)) = wire_attr {
                let tok = self.peek();
                let target_desc = if tok.kind == TokenKind::Eof {
                    "end of file".to_string()
                } else {
                    format!("'{}'", tok.lexeme)
                };
                return Err(format!(
                    "#[wire(...)] at {}:{} is only supported on closed value enums (`type Name = A | B;`), not on {}",
                    attr_span.line, attr_span.col, target_desc
                ));
            } else if self.is_ident("use") {
                items.push(Item::Use(self.parse_use()?));
            } else if self.is_ident("enum") {
                items.push(Item::Enum(self.parse_enum()?));
            } else if self.is_ident("system") {
                items.push(Item::System(self.parse_system()?));
            } else if self.is_ident("invariant") {
                items.push(Item::Invariant(self.parse_invariant()?));
            } else if self.is_ident("fn") {
                items.push(self.parse_fn_or_hole()?);
            } else if self.is_ident("async") {
                self.bump();
                items.push(Item::Hole(self.parse_hole(HoleKind::Effect, true)?));
            } else if self.is_ident("effect") {
                items.push(Item::Hole(self.parse_hole(HoleKind::Effect, false)?));
            } else {
                let tok = self.peek();
                return Err(format!(
                    "Unexpected top-level token '{}' at {}:{}",
                    tok.lexeme, tok.span.line, tok.span.col
                ));
            }
        }
        Ok(SpecFile { items })
    }

    fn parse_container_wire_attr(&mut self) -> Result<(WireCase, Span), String> {
        let hash = self.expect_kind(TokenKind::Hash)?;
        self.expect_kind(TokenKind::LBracket)?;
        let (attr_name, attr_span) = self.expect_ident()?;
        if attr_name != "wire" {
            return Err(format!(
                "Unknown attribute '#[{}]' at {}:{}; only '#[wire(...)]' is supported",
                attr_name, attr_span.line, attr_span.col
            ));
        }
        self.expect_kind(TokenKind::LParen)?;
        let arg = self.peek().clone();
        let wc = match arg.kind {
            TokenKind::Ident(ref case_name) => {
                self.bump();
                WireCase::from_str_name(case_name).ok_or_else(|| {
                    format!(
                        "Unknown wire casing '{}' at {}:{} (expected one of: {})",
                        case_name,
                        arg.span.line,
                        arg.span.col,
                        WireCase::ALL_NAMES.join(", ")
                    )
                })?
            }
            _ => {
                return Err(format!(
                    "Expected wire casing identifier inside #[wire(...)] at {}:{}, found '{}' (expected one of: {})",
                    arg.span.line,
                    arg.span.col,
                    arg.lexeme,
                    WireCase::ALL_NAMES.join(", ")
                ));
            }
        };
        self.expect_kind(TokenKind::RParen)?;
        self.expect_kind(TokenKind::RBracket)?;
        Ok((wc, hash.span))
    }

    fn parse_variant_wire_attr(&mut self) -> Result<(String, Span), String> {
        let hash = self.expect_kind(TokenKind::Hash)?;
        self.expect_kind(TokenKind::LBracket)?;
        let (attr_name, attr_span) = self.expect_ident()?;
        if attr_name != "wire" {
            return Err(format!(
                "Unknown attribute '#[{}]' at {}:{}; only '#[wire(\"...\")]' is supported on variants",
                attr_name, attr_span.line, attr_span.col
            ));
        }
        self.expect_kind(TokenKind::LParen)?;
        let arg = self.peek().clone();
        let literal = match arg.kind {
            TokenKind::StringLit(val) => {
                self.bump();
                val
            }
            _ => {
                return Err(format!(
                    "Expected string literal inside variant #[wire(\"...\")] at {}:{}, found '{}'",
                    arg.span.line, arg.span.col, arg.lexeme
                ));
            }
        };
        self.expect_kind(TokenKind::RParen)?;
        self.expect_kind(TokenKind::RBracket)?;
        Ok((literal, hash.span))
    }

    fn parse_type_union_variant(&mut self) -> Result<TypeUnionVariant, String> {
        let mut wire_name: Option<String> = None;
        while self.peek().kind == TokenKind::Hash {
            let (lit, attr_span) = self.parse_variant_wire_attr()?;
            if wire_name.is_some() {
                return Err(format!(
                    "Duplicate #[wire(...)] attribute on variant at {}:{}",
                    attr_span.line, attr_span.col
                ));
            }
            wire_name = Some(lit);
        }
        let (name, span) = self.expect_ident()?;
        Ok(TypeUnionVariant {
            name,
            wire_name,
            span,
        })
    }

    fn parse_use(&mut self) -> Result<UseDecl, String> {
        let span = self.expect_kw("use")?;
        let mut segments = Vec::new();
        let (first, _) = self.expect_ident()?;
        segments.push(first);

        let mut imported_items = Vec::new();
        while self.peek().kind == TokenKind::ColonColon {
            self.bump();
            if self.peek().kind == TokenKind::LBrace {
                self.bump();
                while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
                    let (item, _) = self.expect_ident()?;
                    imported_items.push(item);
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                    }
                }
                self.expect_kind(TokenKind::RBrace)?;
                break;
            } else {
                let (seg, _) = self.expect_ident()?;
                segments.push(seg);
            }
        }
        self.expect_kind(TokenKind::Semi)?;

        if imported_items.is_empty() {
            if segments.len() < 2 {
                return Err(format!(
                    "Invalid `use` path at {}:{}: expected `module::Item`",
                    span.line, span.col
                ));
            }
            let item = segments.pop().unwrap();
            imported_items.push(item);
        }

        if segments.is_empty() {
            return Err(format!(
                "Invalid `use` path at {}:{}: missing module path",
                span.line, span.col
            ));
        }

        Ok(UseDecl {
            module_path: segments,
            items: imported_items,
            span,
        })
    }

    fn parse_type_expr(&mut self) -> Result<String, String> {
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            self.expect_kind(TokenKind::RParen)?;
            return Ok("()".to_string());
        }
        let (base, _) = self.expect_ident()?;
        if self.peek().kind == TokenKind::LAngle {
            self.bump();
            let mut args = Vec::new();
            while self.peek().kind != TokenKind::RAngle && !self.at_eof() {
                args.push(self.parse_type_expr()?);
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                }
            }
            self.expect_kind(TokenKind::RAngle)?;
            Ok(format!("{}<{}>", base, args.join(", ")))
        } else {
            Ok(base)
        }
    }

    fn parse_fields_braced(&mut self) -> Result<Vec<Field>, String> {
        self.expect_kind(TokenKind::LBrace)?;
        let mut fields = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            let (name, _) = self.expect_ident()?;
            self.expect_kind(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            fields.push(Field { name, ty });
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(fields)
    }

    fn parse_type_or_alias(&mut self, wire_attr: Option<(WireCase, Span)>) -> Result<Item, String> {
        let span = self.expect_kw("type")?;
        let (name, _) = self.expect_ident()?;
        if self.peek().kind == TokenKind::Eq {
            self.bump();
            let is_union = self.peek().kind == TokenKind::Hash
                || (matches!(self.peek().kind, TokenKind::Ident(_))
                    && self.peek_n(1).kind == TokenKind::Pipe);
            if is_union {
                let mut variants = Vec::new();
                variants.push(self.parse_type_union_variant()?);
                while self.peek().kind == TokenKind::Pipe {
                    self.bump();
                    variants.push(self.parse_type_union_variant()?);
                }
                self.expect_kind(TokenKind::Semi)?;
                Ok(Item::TypeUnion(TypeUnionDef {
                    name,
                    wire_case: wire_attr.map(|(wc, _)| wc),
                    variants,
                    span,
                }))
            } else {
                if let Some((_, attr_span)) = wire_attr {
                    return Err(format!(
                        "#[wire(...)] at {}:{} is only supported on closed value enums (`type Name = A | B;`), not on type alias '{}'",
                        attr_span.line, attr_span.col, name
                    ));
                }
                let target = self.parse_type_expr()?;
                self.expect_kind(TokenKind::Semi)?;
                Ok(Item::TypeAlias(TypeAliasDef { name, target, span }))
            }
        } else {
            if let Some((_, attr_span)) = wire_attr {
                return Err(format!(
                    "#[wire(...)] at {}:{} is only supported on closed value enums (`type Name = A | B;`), not on struct type '{}'",
                    attr_span.line, attr_span.col, name
                ));
            }
            let fields = self.parse_fields_braced()?;
            Ok(Item::Type(TypeDef { name, fields, span }))
        }
    }

    fn parse_enum(&mut self) -> Result<EnumDef, String> {
        let span = self.expect_kw("enum")?;
        let (name, _) = self.expect_ident()?;
        let mut type_params = Vec::new();
        if self.peek().kind == TokenKind::LAngle {
            self.bump();
            while self.peek().kind != TokenKind::RAngle && !self.at_eof() {
                let (tp, _) = self.expect_ident()?;
                type_params.push(tp);
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                }
            }
            self.expect_kind(TokenKind::RAngle)?;
        }
        self.expect_kind(TokenKind::LBrace)?;
        let mut variants = Vec::new();
        let mut wildcards = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            if self.peek().kind == TokenKind::Hash {
                let tok = self.peek();
                return Err(format!(
                    "#[wire(...)] at {}:{} is only supported on closed value enums (`type Name = A | B;`), not on state machine enum '{}'",
                    tok.span.line, tok.span.col, name
                ));
            } else if self.peek().kind == TokenKind::Star {
                self.bump();
                while self.peek().kind == TokenKind::Arrow {
                    let arrow = self.bump();
                    wildcards.push(self.parse_transition(arrow.span)?);
                }
            } else {
                variants.push(self.parse_variant()?);
            }
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RBrace)?;

        // Expand `* -> Target on Event` onto every non-terminal variant (excluding Target itself)
        for wc in wildcards {
            for v in &mut variants {
                if v.terminal || v.name == wc.target {
                    continue;
                }
                let already_present = v
                    .transitions
                    .iter()
                    .any(|t| t.target == wc.target && t.event == wc.event && t.guard == wc.guard);
                if !already_present {
                    v.transitions.push(wc.clone());
                }
            }
        }

        Ok(EnumDef {
            name,
            type_params,
            variants,
            span,
        })
    }

    fn parse_variant(&mut self) -> Result<VariantDef, String> {
        let (name, span) = self.expect_ident()?;
        let fields = if self.peek().kind == TokenKind::LBrace {
            self.parse_fields_braced()?
        } else {
            Vec::new()
        };

        let mut terminal = false;
        let mut transitions = Vec::new();

        while self.peek().kind == TokenKind::Arrow {
            let arrow = self.bump();
            if self.peek().kind == TokenKind::Bang {
                self.bump();
                terminal = true;
                continue;
            }
            transitions.push(self.parse_transition(arrow.span)?);
        }

        Ok(VariantDef {
            name,
            fields,
            terminal,
            transitions,
            span,
        })
    }

    fn parse_transition(&mut self, arrow_span: Span) -> Result<Transition, String> {
        let (target, _) = self.expect_ident()?;
        let (field_updates, spread_prev) = if self.peek().kind == TokenKind::LBrace {
            let next1 = &self.peek_n(1).kind;
            let next2 = &self.peek_n(2).kind;
            if *next1 == TokenKind::DotDot
                || (matches!(next1, TokenKind::Ident(_)) && *next2 == TokenKind::Eq)
            {
                self.parse_field_updates_braced()?
            } else if *next1 == TokenKind::RBrace {
                self.bump();
                self.bump();
                (Vec::new(), false)
            } else if matches!(next1, TokenKind::Ident(_)) && *next2 == TokenKind::Colon {
                let _classic_fields = self.parse_fields_braced()?;
                (Vec::new(), false)
            } else {
                let tok = self.peek_n(1);
                return Err(format!(
                    "Expected `field = expr`, `..`, or `field: Type` inside transition target block at {}:{}, found '{}'",
                    tok.span.line, tok.span.col, tok.lexeme
                ));
            }
        } else {
            (Vec::new(), false)
        };
        self.expect_kw("on")?;
        let (event, _) = self.expect_ident()?;
        let event_params = if self.peek().kind == TokenKind::LParen {
            self.parse_event_params()?
        } else {
            Vec::new()
        };
        let guard = if self.is_ident("when") {
            self.bump();
            Some(self.read_expr_until_transition_boundary())
        } else {
            None
        };
        Ok(Transition {
            target,
            event,
            event_params,
            field_updates,
            spread_prev,
            guard,
            span: arrow_span,
        })
    }

    fn parse_event_params(&mut self) -> Result<Vec<EventParam>, String> {
        self.expect_kind(TokenKind::LParen)?;
        let mut params = Vec::new();
        while self.peek().kind != TokenKind::RParen && !self.at_eof() {
            let (name, span) = self.expect_ident()?;
            self.expect_kind(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            params.push(EventParam { name, ty, span });
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RParen)?;
        Ok(params)
    }

    fn parse_field_updates_braced(&mut self) -> Result<(Vec<FieldUpdate>, bool), String> {
        self.expect_kind(TokenKind::LBrace)?;
        let mut updates = Vec::new();
        let mut spread_prev = false;
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            if self.peek().kind == TokenKind::DotDot {
                let dotdot = self.bump();
                if self.is_ident("prev") {
                    self.bump();
                }
                if spread_prev {
                    return Err(format!(
                        "Duplicate `..` spread in field update block at {}:{}",
                        dotdot.span.line, dotdot.span.col
                    ));
                }
                spread_prev = true;
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                }
                continue;
            }
            let (field, span) = self.expect_ident()?;
            self.expect_kind(TokenKind::Eq)?;
            let expr = self.read_expr_until_field_update_boundary();
            if expr.trim().is_empty() {
                return Err(format!(
                    "Empty field update expression for '{}' at {}:{}",
                    field, span.line, span.col
                ));
            }
            updates.push(FieldUpdate { field, expr, span });
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok((updates, spread_prev))
    }

    fn read_expr_until_field_update_boundary(&mut self) -> String {
        let mut parts = Vec::new();
        let mut paren_depth: usize = 0;
        let mut brace_depth: usize = 0;
        let mut bracket_depth: usize = 0;
        while !self.at_eof() {
            if paren_depth == 0
                && brace_depth == 0
                && bracket_depth == 0
                && matches!(self.peek().kind, TokenKind::Comma | TokenKind::RBrace)
            {
                break;
            }
            let tok = self.bump();
            match tok.kind {
                TokenKind::LParen => paren_depth += 1,
                TokenKind::RParen => paren_depth = paren_depth.saturating_sub(1),
                TokenKind::LBrace => brace_depth += 1,
                TokenKind::RBrace => brace_depth = brace_depth.saturating_sub(1),
                TokenKind::LBracket => bracket_depth += 1,
                TokenKind::RBracket => bracket_depth = bracket_depth.saturating_sub(1),
                _ => {}
            }
            parts.push(tok.lexeme);
        }
        format_expr_tokens(&parts)
    }

    fn parse_call_args(&mut self) -> Result<Vec<String>, String> {
        self.expect_kind(TokenKind::LParen)?;
        let mut args = Vec::new();
        while self.peek().kind != TokenKind::RParen && !self.at_eof() {
            let arg_span = self.peek().span.clone();
            let expr = self.read_expr_until_arg_boundary();
            if expr.trim().is_empty() {
                return Err(format!(
                    "Empty event argument expression at {}:{}",
                    arg_span.line, arg_span.col
                ));
            }
            args.push(expr);
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RParen)?;
        Ok(args)
    }

    fn read_expr_until_arg_boundary(&mut self) -> String {
        let mut parts = Vec::new();
        let mut paren_depth: usize = 0;
        let mut brace_depth: usize = 0;
        let mut bracket_depth: usize = 0;
        while !self.at_eof() {
            if paren_depth == 0
                && brace_depth == 0
                && bracket_depth == 0
                && matches!(
                    self.peek().kind,
                    TokenKind::Comma | TokenKind::RParen | TokenKind::Semi
                )
            {
                break;
            }
            let tok = self.bump();
            match tok.kind {
                TokenKind::LParen => paren_depth += 1,
                TokenKind::RParen => paren_depth = paren_depth.saturating_sub(1),
                TokenKind::LBrace => brace_depth += 1,
                TokenKind::RBrace => brace_depth = brace_depth.saturating_sub(1),
                TokenKind::LBracket => bracket_depth += 1,
                TokenKind::RBracket => bracket_depth = bracket_depth.saturating_sub(1),
                _ => {}
            }
            parts.push(tok.lexeme);
        }
        format_expr_tokens(&parts)
    }

    fn read_expr_until_transition_boundary(&mut self) -> String {
        let mut parts = Vec::new();
        let mut paren_depth: usize = 0;
        while !self.at_eof() {
            if paren_depth == 0
                && matches!(
                    self.peek().kind,
                    TokenKind::Comma | TokenKind::Arrow | TokenKind::RBrace | TokenKind::Semi
                )
            {
                break;
            }
            let tok = self.bump();
            if tok.kind == TokenKind::LParen {
                paren_depth += 1;
            } else if tok.kind == TokenKind::RParen {
                paren_depth = paren_depth.saturating_sub(1);
            }
            parts.push(tok.lexeme);
        }
        format_expr_tokens(&parts)
    }

    fn read_expr_until_semi(&mut self) -> Result<String, String> {
        let mut parts = Vec::new();
        while !self.at_eof() && self.peek().kind != TokenKind::Semi {
            parts.push(self.bump().lexeme);
        }
        self.expect_kind(TokenKind::Semi)?;
        Ok(format_expr_tokens(&parts))
    }

    fn parse_system(&mut self) -> Result<SystemDef, String> {
        let span = self.expect_kw("system")?;
        let (name, _) = self.expect_ident()?;
        self.expect_kind(TokenKind::LBrace)?;
        let mut fields = Vec::new();
        let mut atomics = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            if self.is_ident("atomic") {
                atomics.push(self.parse_atomic()?);
                continue;
            }
            let (fname, fspan) = self.expect_ident()?;
            self.expect_kind(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            let initial = if self.peek().kind == TokenKind::Eq {
                self.bump();
                let (init, _) = self.expect_ident()?;
                Some(init)
            } else {
                None
            };
            fields.push(SystemField {
                name: fname,
                ty,
                initial,
                span: fspan,
            });
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(SystemDef {
            name,
            fields,
            atomics,
            span,
        })
    }

    fn parse_atomic(&mut self) -> Result<AtomicAction, String> {
        let span = self.expect_kw("atomic")?;
        let (name, _) = self.expect_ident()?;
        let params = if self.peek().kind == TokenKind::LParen {
            self.parse_event_params()?
        } else {
            Vec::new()
        };
        self.expect_kind(TokenKind::LBrace)?;
        let mut requires = Vec::new();
        let mut steps = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            if self.is_ident("require") && self.peek_n(1).kind != TokenKind::Colon {
                let rspan = self.bump().span;
                let expr = self.read_expr_until_semi()?;
                if expr.trim().is_empty() {
                    return Err(format!(
                        "Empty `require` precondition in atomic '{}' at {}:{}",
                        name, rspan.line, rspan.col
                    ));
                }
                requires.push(AtomicRequire { expr, span: rspan });
                continue;
            }
            let (field, sspan) = self.expect_ident()?;
            self.expect_kind(TokenKind::Colon)?;
            let from = if self.peek().kind == TokenKind::Star {
                self.bump();
                "*".to_string()
            } else {
                let (ident, _) = self.expect_ident()?;
                ident
            };
            self.expect_kind(TokenKind::Arrow)?;
            let (to, _) = self.expect_ident()?;
            self.expect_kw("on")?;
            let (event, _) = self.expect_ident()?;
            let event_args = if self.peek().kind == TokenKind::LParen {
                self.parse_call_args()?
            } else {
                Vec::new()
            };
            self.expect_kind(TokenKind::Semi)?;
            steps.push(AtomicStep {
                field,
                from,
                to,
                event,
                event_args,
                span: sspan,
            });
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(AtomicAction {
            name,
            params,
            requires,
            steps,
            span,
        })
    }

    fn parse_invariant(&mut self) -> Result<InvariantDef, String> {
        let span = self.expect_kw("invariant")?;
        let (target, _) = self.expect_ident()?;
        self.expect_kind(TokenKind::LBrace)?;
        let mut clauses = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            let cspan = self.peek().span.clone();
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && self.peek_n(1).kind == TokenKind::Arrow
            {
                let (from, _) = self.expect_ident()?;
                self.expect_kind(TokenKind::Arrow)?;
                let (to, _) = self.expect_ident()?;
                let event = if self.is_ident("on") {
                    self.bump();
                    let (ev, _) = self.expect_ident()?;
                    Some(ev)
                } else {
                    None
                };
                let exprs = self.parse_expr_block()?;
                clauses.push(InvariantClause::Transition {
                    from,
                    to,
                    event,
                    exprs,
                    span: cspan,
                });
            } else if matches!(self.peek().kind, TokenKind::Ident(_))
                && self.peek_n(1).kind == TokenKind::LBrace
            {
                let (state, _) = self.expect_ident()?;
                let exprs = self.parse_expr_block()?;
                clauses.push(InvariantClause::State {
                    state,
                    exprs,
                    span: cspan,
                });
            } else {
                let expr = self.read_expr_until_semi()?;
                clauses.push(InvariantClause::Global { expr, span: cspan });
            }
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(InvariantDef {
            target,
            clauses,
            span,
        })
    }

    fn parse_expr_block(&mut self) -> Result<Vec<String>, String> {
        self.expect_kind(TokenKind::LBrace)?;
        let mut exprs = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            exprs.push(self.read_expr_until_semi()?);
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(exprs)
    }

    fn parse_fn_or_hole(&mut self) -> Result<Item, String> {
        let span = self.expect_kw("fn")?;
        let (name, _) = self.expect_ident()?;
        self.expect_kind(TokenKind::LParen)?;
        let mut params = Vec::new();
        while self.peek().kind != TokenKind::RParen && !self.at_eof() {
            let (pname, _) = self.expect_ident()?;
            self.expect_kind(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            params.push(Field { name: pname, ty });
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RParen)?;
        let ret_ty = if self.peek().kind == TokenKind::Arrow {
            self.bump();
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        if self.peek().kind == TokenKind::Eq {
            self.bump();
            let Some(ret_ty) = ret_ty else {
                return Err(format!(
                    "Pure function '{}' at {}:{} must declare a return type (`-> Type = <expr>;`)",
                    name, span.line, span.col
                ));
            };
            let body = self.read_expr_until_semi()?;
            if body.trim().is_empty() {
                return Err(format!(
                    "Pure function '{}' at {}:{} has an empty expression body",
                    name, span.line, span.col
                ));
            }
            Ok(Item::PureFn(PureFnDef {
                name,
                params,
                ret_ty,
                body,
                span,
            }))
        } else {
            self.expect_kw("implement")?;
            self.expect_kind(TokenKind::Semi)?;
            Ok(Item::Hole(HoleDef {
                kind: HoleKind::PureFn,
                is_async: false,
                name,
                params,
                ret_ty,
                span,
            }))
        }
    }

    fn parse_hole(&mut self, kind: HoleKind, is_async: bool) -> Result<HoleDef, String> {
        let span = match kind {
            HoleKind::PureFn => self.expect_kw("fn")?,
            HoleKind::Effect => self.expect_kw("effect")?,
        };
        let (name, _) = self.expect_ident()?;
        self.expect_kind(TokenKind::LParen)?;
        let mut params = Vec::new();
        while self.peek().kind != TokenKind::RParen && !self.at_eof() {
            let (pname, _) = self.expect_ident()?;
            self.expect_kind(TokenKind::Colon)?;
            let ty = self.parse_type_expr()?;
            params.push(Field { name: pname, ty });
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RParen)?;
        let ret_ty = if self.peek().kind == TokenKind::Arrow {
            self.bump();
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        self.expect_kw("implement")?;
        self.expect_kind(TokenKind::Semi)?;
        Ok(HoleDef {
            kind,
            is_async,
            name,
            params,
            ret_ty,
            span,
        })
    }
}

fn format_expr_tokens(parts: &[String]) -> String {
    let mut out = String::new();
    for (idx, tok) in parts.iter().enumerate() {
        if idx > 0 {
            let prev = parts[idx - 1].as_str();
            let no_space = prev == "."
                || tok == "."
                || prev == "::"
                || tok == "::"
                || prev == "("
                || tok == ")"
                || (tok == "(" && prev.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                || prev == "!"
                || tok == ","
                || (prev == "<" && tok == "<")
                || (prev == ">" && tok == ">");
            if !no_space {
                out.push(' ');
            }
        }
        out.push_str(tok);
    }
    out
}
