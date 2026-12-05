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
            let annotations = self.parse_annotations()?;
            if self.is_ident("type") {
                items.push(Item::Type(self.parse_type(annotations)?));
            } else if self.is_ident("enum") {
                items.push(Item::Enum(self.parse_enum(annotations)?));
            } else if self.is_ident("system") {
                items.push(Item::System(self.parse_system(annotations)?));
            } else if self.is_ident("rule") {
                items.push(Item::Rule(self.parse_rule()?));
            } else if self.is_ident("invariant") {
                items.push(Item::Invariant(self.parse_invariant()?));
            } else if self.is_ident("fn") {
                items.push(Item::Hole(self.parse_hole(annotations, HoleKind::PureFn)?));
            } else if self.is_ident("effect") {
                items.push(Item::Hole(self.parse_hole(annotations, HoleKind::Effect)?));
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

    fn parse_annotations(&mut self) -> Result<Vec<Annotation>, String> {
        let mut anns = Vec::new();
        while self.peek().kind == TokenKind::At {
            let at = self.bump();
            let (name, _) = self.expect_ident()?;
            let mut args = Vec::new();
            if self.peek().kind == TokenKind::LParen {
                self.bump();
                while self.peek().kind != TokenKind::RParen && !self.at_eof() {
                    let (arg, _) = self.expect_ident()?;
                    args.push(arg);
                    if self.peek().kind == TokenKind::Comma {
                        self.bump();
                    }
                }
                self.expect_kind(TokenKind::RParen)?;
            }
            anns.push(Annotation {
                name,
                args,
                span: at.span,
            });
        }
        Ok(anns)
    }

    fn parse_type_expr(&mut self) -> Result<String, String> {
        // Supports (), Foo, Vec<Bar>, Map<K, V>, Result<T, E>, Option<T>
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

    fn parse_type(&mut self, annotations: Vec<Annotation>) -> Result<TypeDef, String> {
        let span = self.expect_kw("type")?;
        let (name, _) = self.expect_ident()?;
        let fields = self.parse_fields_braced()?;
        Ok(TypeDef {
            annotations,
            name,
            fields,
            span,
        })
    }

    fn parse_enum(&mut self, annotations: Vec<Annotation>) -> Result<EnumDef, String> {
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
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            variants.push(self.parse_variant()?);
            if self.peek().kind == TokenKind::Comma {
                self.bump();
            }
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(EnumDef {
            annotations,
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
            let (target, _) = self.expect_ident()?;
            let mut guard = None;
            let trigger = if self.is_ident("on") {
                self.bump();
                let (ev, _) = self.expect_ident()?;
                if self.is_ident("when") {
                    self.bump();
                    guard = Some(self.read_expr_until_transition_boundary());
                }
                Trigger::Event(ev)
            } else if self.is_ident("after") {
                self.bump();
                let dur = self.bump().lexeme;
                Trigger::After(dur)
            } else if self.is_ident("when") {
                self.bump();
                let cond = self.read_expr_until_transition_boundary();
                Trigger::When(cond)
            } else {
                let tok = self.peek();
                return Err(format!(
                    "Expected 'on', 'after', or 'when' after '-> {}', found '{}' at {}:{}",
                    target, tok.lexeme, tok.span.line, tok.span.col
                ));
            };
            transitions.push(Transition {
                target,
                trigger,
                guard,
                span: arrow.span,
            });
        }

        Ok(VariantDef {
            name,
            fields,
            terminal,
            transitions,
            span,
        })
    }

    fn read_expr_until_transition_boundary(&mut self) -> String {
        let mut parts = Vec::new();
        while !self.at_eof()
            && !matches!(
                self.peek().kind,
                TokenKind::Comma | TokenKind::Arrow | TokenKind::RBrace | TokenKind::Semi
            )
        {
            parts.push(self.bump().lexeme);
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

    fn parse_system(&mut self, annotations: Vec<Annotation>) -> Result<SystemDef, String> {
        let span = self.expect_kw("system")?;
        let (name, _) = self.expect_ident()?;
        self.expect_kind(TokenKind::LBrace)?;
        let mut fields = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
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
            annotations,
            name,
            fields,
            span,
        })
    }

    fn parse_rule(&mut self) -> Result<RuleDef, String> {
        let span = self.expect_kw("rule")?;
        let (target, _) = self.expect_ident()?;
        self.expect_kind(TokenKind::LBrace)?;
        let mut clauses = Vec::new();
        while self.peek().kind != TokenKind::RBrace && !self.at_eof() {
            let cspan = self.peek().span.clone();
            let mut cond_parts = Vec::new();
            while !self.at_eof() && self.peek().kind != TokenKind::FatArrow {
                cond_parts.push(self.bump().lexeme);
            }
            self.expect_kind(TokenKind::FatArrow)?;
            let action = self.read_expr_until_semi()?;
            clauses.push(RuleClause {
                condition: format_expr_tokens(&cond_parts),
                action,
                span: cspan,
            });
        }
        self.expect_kind(TokenKind::RBrace)?;
        Ok(RuleDef {
            target,
            clauses,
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
            // Case 1: `From -> To { expr; ... }`
            if matches!(self.peek().kind, TokenKind::Ident(_))
                && self.peek_n(1).kind == TokenKind::Arrow
            {
                let (from, _) = self.expect_ident()?;
                self.expect_kind(TokenKind::Arrow)?;
                let (to, _) = self.expect_ident()?;
                let exprs = self.parse_expr_block()?;
                clauses.push(InvariantClause::Transition {
                    from,
                    to,
                    exprs,
                    span: cspan,
                });
            // Case 2: `State { expr; ... }`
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
            // Case 3: Global expression `expr;`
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

    fn parse_hole(
        &mut self,
        annotations: Vec<Annotation>,
        kind: HoleKind,
    ) -> Result<HoleDef, String> {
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
            annotations,
            kind,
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
                || prev == "("
                || tok == ")"
                || prev == "!"
                || tok == ",";
            if !no_space {
                out.push(' ');
            }
        }
        out.push_str(tok);
    }
    out
}
