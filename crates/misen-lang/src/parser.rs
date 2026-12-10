use crate::lexer::{Span, Token, TokenKind};
use glam::Vec3;
use misen_core::*;
use std::collections::HashMap;

type PosArgs = Vec<(Expr, Span)>;
type KwArgs = Vec<(String, Expr, Span)>;
type ArgList = (PosArgs, KwArgs);

#[derive(Debug, Clone)]
enum Expr {
    Number(f32),
    String(String),
    Bool(bool),
    Aspect(String),
    Ident(String),
    Anchor(String, String),
    Tuple(Vec<Expr>),
    Range2(f32, f32),
    Range3(f32, f32, f32),
    Call {
        name: String,
        pos: Vec<(Expr, Span)>,
        kw: Vec<(String, Expr, Span)>,
        span: Span,
    },
    Pipe {
        base: Box<Expr>,
        stages: Vec<CallStage>,
    },
}

#[derive(Debug, Clone)]
struct CallStage {
    name: String,
    pos: Vec<(Expr, Span)>,
    kw: Vec<(String, Expr, Span)>,
    span: Span,
}

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    consts: HashMap<String, Expr>,
}

impl Parser {
    pub fn new(mut tokens: Vec<Token>) -> Self {
        if tokens.is_empty() {
            tokens.push(Token {
                kind: TokenKind::Eof,
                span: Span { line: 1, col: 1 },
            });
        }
        Self {
            tokens,
            pos: 0,
            consts: HashMap::new(),
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        let idx = (self.pos + offset).min(self.tokens.len() - 1);
        &self.tokens[idx]
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek().kind, TokenKind::Newline) {
            self.advance();
        }
    }

    fn err(&self, span: Span, msg: impl Into<String>, hint: Option<&str>) -> MisenError {
        MisenError::Syntax {
            line: span.line,
            col: span.col,
            message: msg.into(),
            hint: hint.map(str::to_string),
        }
    }

    pub fn parse_stage_ir(&mut self) -> Result<StageIR, MisenError> {
        let mut stage = StageSpec::default();
        let mut actors: Vec<ActorSpec> = Vec::new();
        let mut shots: Vec<ShotSpec> = Vec::new();
        let mut queries: Vec<InlineQuery> = Vec::new();
        let mut shot_cursor = 0.0_f32;

        loop {
            self.skip_newlines();
            if matches!(self.peek().kind, TokenKind::Eof) {
                break;
            }

            // Assignment: ident = expr
            let is_assign = matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Eq);

            if is_assign {
                let lhs_tok = self.advance();
                let lhs = match lhs_tok.kind {
                    TokenKind::Ident(s) => s,
                    _ => unreachable!(),
                };
                self.advance(); // consume '='
                let expr = self.parse_expr()?;
                self.apply_assignment(
                    &lhs,
                    lhs_tok.span,
                    expr,
                    &mut stage,
                    &mut actors,
                    &mut shots,
                    &mut shot_cursor,
                )?;
            } else {
                let span = self.peek().span;
                let expr = self.parse_expr()?;
                self.apply_statement(expr, span, &mut actors, &mut queries)?;
            }

            if !matches!(self.peek().kind, TokenKind::Newline | TokenKind::Eof) {
                let tok = self.peek().clone();
                return Err(self.err(
                    tok.span,
                    format!("unexpected token {:?} at end of statement", tok.kind),
                    Some("separate statements with newlines or chain ops with '|'"),
                ));
            }
        }

        Ok(StageIR {
            stage,
            actors,
            shots,
            queries,
        })
    }

    fn parse_expr(&mut self) -> Result<Expr, MisenError> {
        let mut base = self.parse_range()?;
        if matches!(self.peek().kind, TokenKind::Pipe) {
            let mut stages = Vec::new();
            while matches!(self.peek().kind, TokenKind::Pipe) {
                self.advance();
                let stage = self.parse_call_stage()?;
                stages.push(stage);
            }
            base = Expr::Pipe {
                base: Box::new(base),
                stages,
            };
        }
        Ok(base)
    }

    fn parse_range(&mut self) -> Result<Expr, MisenError> {
        let first = self.parse_add()?;
        if matches!(self.peek().kind, TokenKind::DotDot) {
            let sp = self.advance().span;
            let second = self.parse_add()?;
            let a = self.eval_num(&first, sp)?;
            let b = self.eval_num(&second, sp)?;
            if matches!(self.peek().kind, TokenKind::DotDot) {
                let sp2 = self.advance().span;
                let third = self.parse_add()?;
                let c = self.eval_num(&third, sp2)?;
                return Ok(Expr::Range3(a, b, c));
            }
            return Ok(Expr::Range2(a, b));
        }
        Ok(first)
    }

    fn parse_add(&mut self) -> Result<Expr, MisenError> {
        let mut lhs = self.parse_mul()?;
        while matches!(self.peek().kind, TokenKind::Plus | TokenKind::Minus) {
            let op = self.advance();
            let rhs = self.parse_mul()?;
            let a = self.eval_num(&lhs, op.span)?;
            let b = self.eval_num(&rhs, op.span)?;
            lhs = Expr::Number(if matches!(op.kind, TokenKind::Plus) {
                a + b
            } else {
                a - b
            });
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, MisenError> {
        let mut lhs = self.parse_unary()?;
        while matches!(self.peek().kind, TokenKind::Star | TokenKind::Slash) {
            let op = self.advance();
            let rhs = self.parse_unary()?;
            let a = self.eval_num(&lhs, op.span)?;
            let b = self.eval_num(&rhs, op.span)?;
            lhs = Expr::Number(if matches!(op.kind, TokenKind::Star) {
                a * b
            } else {
                if b.abs() < 1e-8 {
                    return Err(self.err(op.span, "division by zero", None));
                }
                a / b
            });
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, MisenError> {
        if matches!(self.peek().kind, TokenKind::Plus | TokenKind::Minus) {
            let op = self.advance();
            let val = self.parse_unary()?;
            let n = self.eval_num(&val, op.span)?;
            return Ok(Expr::Number(if matches!(op.kind, TokenKind::Minus) {
                -n
            } else {
                n
            }));
        }
        self.parse_atom()
    }

    fn parse_atom(&mut self) -> Result<Expr, MisenError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Number(n) => {
                self.advance();
                Ok(Expr::Number(n))
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(Expr::String(s))
            }
            TokenKind::Aspect(s) => {
                self.advance();
                Ok(Expr::Aspect(s))
            }
            TokenKind::LParen => {
                self.advance();
                let mut items = Vec::new();
                while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
                    items.push(self.parse_expr()?);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                if !matches!(self.peek().kind, TokenKind::RParen) {
                    return Err(self.err(self.peek().span, "expected ')'", None));
                }
                self.advance();
                if items.len() == 1 {
                    Ok(items.remove(0))
                } else {
                    Ok(Expr::Tuple(items))
                }
            }
            TokenKind::Ident(name) => {
                self.advance();
                if name == "true" {
                    return Ok(Expr::Bool(true));
                }
                if name == "false" {
                    return Ok(Expr::Bool(false));
                }
                if matches!(self.peek().kind, TokenKind::LParen) {
                    let (pos, kw) = self.parse_arg_list()?;
                    return Ok(Expr::Call {
                        name,
                        pos,
                        kw,
                        span: tok.span,
                    });
                }
                if matches!(self.peek().kind, TokenKind::Dot) {
                    self.advance();
                    let next = self.advance();
                    if let TokenKind::Ident(anchor) = next.kind {
                        return Ok(Expr::Anchor(name, anchor));
                    }
                    return Err(self.err(
                        next.span,
                        "expected anchor name after '.'",
                        Some("valid anchors: head, chest, pelvis, hand_r, hand_l, feet"),
                    ));
                }
                if let Some(val) = self.consts.get(&name).cloned() {
                    return Ok(val);
                }
                Ok(Expr::Ident(name))
            }
            _ => Err(self.err(
                tok.span,
                format!("unexpected token {:?}", tok.kind),
                Some("expected an expression, call, number, string, or tuple"),
            )),
        }
    }

    fn parse_call_stage(&mut self) -> Result<CallStage, MisenError> {
        let tok = self.advance();
        let name = match tok.kind {
            TokenKind::Ident(s) => s,
            other => {
                return Err(self.err(
                    tok.span,
                    format!("expected pipeline operator name after '|', got {other:?}"),
                    None,
                ))
            }
        };
        let (pos, kw) = self.parse_arg_list()?;
        Ok(CallStage {
            name,
            pos,
            kw,
            span: tok.span,
        })
    }

    fn parse_arg_list(&mut self) -> Result<ArgList, MisenError> {
        if !matches!(self.peek().kind, TokenKind::LParen) {
            return Err(self.err(self.peek().span, "expected '(' for call arguments", None));
        }
        self.advance();
        let mut pos = Vec::new();
        let mut kw = Vec::new();
        while !matches!(self.peek().kind, TokenKind::RParen | TokenKind::Eof) {
            let is_kw = matches!(self.peek().kind, TokenKind::Ident(_))
                && matches!(self.peek_at(1).kind, TokenKind::Eq);
            if is_kw {
                let ktok = self.advance();
                let k = match ktok.kind {
                    TokenKind::Ident(s) => s,
                    _ => unreachable!(),
                };
                self.advance(); // '='
                let v = self.parse_expr()?;
                if kw.iter().any(|(existing, _, _)| existing == &k) {
                    return Err(self.err(
                        ktok.span,
                        format!("duplicate keyword argument '{k}'"),
                        Some("specify each keyword argument at most once"),
                    ));
                }
                kw.push((k, v, ktok.span));
            } else {
                let sp = self.peek().span;
                let v = self.parse_expr()?;
                pos.push((v, sp));
            }
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        if !matches!(self.peek().kind, TokenKind::RParen) {
            return Err(self.err(self.peek().span, "expected ')' to close call", None));
        }
        self.advance();
        Ok((pos, kw))
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_assignment(
        &mut self,
        lhs: &str,
        lhs_span: Span,
        expr: Expr,
        stage: &mut StageSpec,
        actors: &mut Vec<ActorSpec>,
        shots: &mut Vec<ShotSpec>,
        shot_cursor: &mut f32,
    ) -> Result<(), MisenError> {
        let (base, stages) = match expr {
            Expr::Pipe { base, stages } => (*base, stages),
            other => (other, Vec::new()),
        };

        match base {
            Expr::Number(_) | Expr::Tuple(_) | Expr::Range2(_, _) | Expr::Range3(_, _, _)
                if stages.is_empty() =>
            {
                self.consts.insert(lhs.to_string(), base);
                Ok(())
            }
            Expr::Call {
                ref name,
                ref pos,
                ref kw,
                span,
            } if name == "cyclorama" || name == "void" => {
                stage.kind = if name == "void" {
                    StageKind::Void
                } else {
                    StageKind::Cyclorama
                };
                if let Some(g) = self.get_kw_num(kw, "grey")? {
                    stage.grey = g.clamp(0.05, 0.98);
                }
                if let Some(s) = self.get_kw_num(kw, "shadow")? {
                    stage.shadow = s.clamp(0.0, 1.0);
                }
                self.reject_unknown_kwargs(kw, &["grey", "shadow"])?;
                self.reject_extra_pos(pos, 0, name)?;
                let _ = span;
                self.consts.remove(lhs);
                for st in &stages {
                    self.apply_stage_op(stage, st)?;
                }
                Ok(())
            }
            Expr::Call {
                ref name,
                ref pos,
                ref kw,
                span,
            } if name == "mannequin" || name == "actor" => {
                self.reject_unknown_kwargs(kw, &["at", "yaw", "scale"])?;
                self.reject_extra_pos(pos, 1, name)?;
                let asset = self
                    .get_pos_str(pos, 0)
                    .ok_or_else(|| {
                        self.err(
                            span,
                            format!("{name}(...) requires an asset id string, e.g. mannequin(\"female\") or mannequin(\"male\")"),
                            Some("run `misen assets --kind mannequin` to list mannequins"),
                        )
                    })?;
                let at = self.get_kw_vec3(kw, "at")?.unwrap_or(Vec3::ZERO);
                let yaw_deg = self.get_kw_num(kw, "yaw")?.unwrap_or(0.0);
                let scale = self.get_kw_num(kw, "scale")?.unwrap_or(1.0).max(0.1);
                let mut actor = ActorSpec {
                    name: lhs.to_string(),
                    asset,
                    at,
                    yaw_deg,
                    scale,
                    place: None,
                    face: None,
                    look_at: None,
                    equips: Vec::new(),
                    garments: Vec::new(),
                    tint: TintSpec::default(),
                    timeline: Vec::new(),
                };
                for st in &stages {
                    self.apply_actor_op(&mut actor, st)?;
                }
                self.consts.remove(lhs);
                actors.push(actor);
                Ok(())
            }
            Expr::Call {
                ref name,
                ref pos,
                ref kw,
                span,
            } if name == "cam" => {
                self.reject_unknown_kwargs(kw, &["lens", "dutch", "roll", "shake"])?;
                self.reject_extra_pos(pos, 0, "cam")?;
                let lens_mm = self
                    .get_kw_range(kw, "lens")?
                    .unwrap_or_else(|| RangeVal::constant(50.0));
                let dutch_deg = self
                    .get_kw_num(kw, "dutch")?
                    .or(self.get_kw_num(kw, "roll")?)
                    .unwrap_or(0.0);
                let mut handheld = self.get_kw_num(kw, "shake")?.map(|amp| HandheldSpec {
                    amp,
                    freq: 1.6,
                });
                let mut speed = SpeedRamp::default();
                let mut movement: Option<CameraMove> = None;
                let mut cut_span: Option<(f32, f32)> = None;
                let mut transition = TransitionSpec::default();

                for st in &stages {
                    match st.name.as_str() {
                        "handheld" | "shake" => {
                            self.reject_unknown_kwargs(&st.kw, &["amp", "freq"])?;
                            self.reject_extra_pos(&st.pos, 1, &st.name)?;
                            let amp = if let Some(v) = self.get_kw_num(&st.kw, "amp")? {
                                v
                            } else if let Some((e, sp)) = st.pos.first() {
                                self.eval_num(e, *sp)?
                            } else {
                                0.015
                            };
                            let freq = self.get_kw_num(&st.kw, "freq")?.unwrap_or(1.6);
                            handheld = Some(HandheldSpec { amp, freq });
                        }
                        "speed" => {
                            self.reject_unknown_kwargs(&st.kw, &[])?;
                            self.reject_extra_pos(&st.pos, 1, "speed")?;
                            if let Some((e, sp)) = st.pos.first() {
                                speed = self.eval_speed(e, *sp)?;
                            } else {
                                return Err(self.err(
                                    st.span,
                                    "speed(...) requires a rate or range like speed(0.35) or speed(1.0..0.35..1.0)",
                                    None,
                                ));
                            }
                        }
                        "cut" => {
                            self.reject_unknown_kwargs(&st.kw, &["dur"])?;
                            self.reject_extra_pos(&st.pos, 2, "cut")?;
                            if cut_span.is_some() {
                                return Err(self.err(
                                    st.span,
                                    format!("shot '{lhs}' defines multiple cut/dissolve timing ops"),
                                    Some("use only one cut(...) or dissolve(...) per shot"),
                                ));
                            }
                            if let Some(dur) = self.get_kw_num(&st.kw, "dur")? {
                                let t0 = *shot_cursor;
                                let t1 = t0 + dur;
                                *shot_cursor = t1;
                                cut_span = Some((t0, t1));
                            } else if st.pos.len() >= 2 {
                                let t0 = self.eval_num(&st.pos[0].0, st.pos[0].1)?;
                                let t1 = self.eval_num(&st.pos[1].0, st.pos[1].1)?;
                                *shot_cursor = shot_cursor.max(t1);
                                cut_span = Some((t0, t1));
                            } else {
                                return Err(self.err(
                                    st.span,
                                    "cut(...) requires cut(t0, t1) or cut(dur=1.8)",
                                    None,
                                ));
                            }
                        }
                        "dissolve" => {
                            self.reject_unknown_kwargs(&st.kw, &["dur", "over"])?;
                            self.reject_extra_pos(&st.pos, 0, "dissolve")?;
                            if cut_span.is_some() {
                                return Err(self.err(
                                    st.span,
                                    format!("shot '{lhs}' defines multiple cut/dissolve timing ops"),
                                    Some("use only one cut(...) or dissolve(...) per shot"),
                                ));
                            }
                            let dur = self
                                .get_kw_num(&st.kw, "dur")?
                                .ok_or_else(|| self.err(st.span, "dissolve(...) requires dur=", None))?;
                            let over = self.get_kw_num(&st.kw, "over")?.unwrap_or(0.35);
                            let t0 = *shot_cursor;
                            let t1 = t0 + dur;
                            *shot_cursor = t1;
                            transition.dissolve_over = over.max(0.0);
                            cut_span = Some((t0, t1));
                        }
                        "fade_in" => {
                            self.reject_unknown_kwargs(&st.kw, &["dur"])?;
                            self.reject_extra_pos(&st.pos, 1, "fade_in")?;
                            let d = if let Some(v) = self.get_kw_num(&st.kw, "dur")? {
                                v
                            } else if let Some((e, sp)) = st.pos.first() {
                                self.eval_num(e, *sp)?
                            } else {
                                0.4
                            };
                            transition.fade_in = d.max(0.0);
                        }
                        "fade_out" => {
                            self.reject_unknown_kwargs(&st.kw, &["dur"])?;
                            self.reject_extra_pos(&st.pos, 1, "fade_out")?;
                            let d = if let Some(v) = self.get_kw_num(&st.kw, "dur")? {
                                v
                            } else if let Some((e, sp)) = st.pos.first() {
                                self.eval_num(e, *sp)?
                            } else {
                                0.4
                            };
                            transition.fade_out = d.max(0.0);
                        }
                        _ => {
                            if movement.is_some() {
                                return Err(self.err(
                                    st.span,
                                    format!("shot '{lhs}' defines multiple conflicting camera moves (extra '{}')", st.name),
                                    Some("each shot supports one primary camera move (frame/track/orbit/push/crane/ots/...)"),
                                ));
                            }
                            movement = Some(self.parse_camera_move(st)?);
                        }
                    }
                }

                let (t_start, t_end) = cut_span.ok_or_else(|| {
                    self.err(
                        span,
                        format!("shot '{lhs}' is missing a timing operator"),
                        Some("append `| cut(dur=2.0)` or `| cut(0.0, 2.0)`"),
                    )
                })?;
                let movement = movement.ok_or_else(|| {
                    self.err(
                        span,
                        format!("shot '{lhs}' is missing a camera move operator"),
                        Some("append e.g. `| frame(hero, shot=ms)` or `| orbit(hero.chest, r=3.5, yaw=-30..60, h=1.3)`"),
                    )
                })?;

                self.consts.remove(lhs);
                shots.push(ShotSpec {
                    name: lhs.to_string(),
                    lens_mm,
                    dutch_deg,
                    handheld,
                    speed,
                    movement,
                    t_start,
                    t_end,
                    transition,
                });
                Ok(())
            }
            _ => Err(self.err(
                lhs_span,
                format!("unsupported assignment expression for '{lhs}'"),
                Some("top-level assignments must be constants, stage=cyclorama(...), actor=mannequin(...), or shot=cam(...)"),
            )),
        }
    }

    fn apply_statement(
        &mut self,
        expr: Expr,
        span: Span,
        actors: &mut [ActorSpec],
        queries: &mut Vec<InlineQuery>,
    ) -> Result<(), MisenError> {
        match expr {
            Expr::Pipe { base, stages } => {
                if let Expr::Ident(actor_name) = *base {
                    let actor = actors
                        .iter_mut()
                        .find(|a| a.name == actor_name)
                        .ok_or_else(|| {
                            self.err(
                                span,
                                format!("unknown actor '{actor_name}' in pipeline"),
                                Some("declare the actor first with `name = mannequin(\"female\")`"),
                            )
                        })?;
                    for st in &stages {
                        self.apply_actor_op(actor, st)?;
                    }
                    Ok(())
                } else {
                    Err(self.err(
                        span,
                        "standalone pipeline must start with a declared actor name",
                        None,
                    ))
                }
            }
            Expr::Call {
                name,
                pos,
                kw,
                span,
            } => match name.as_str() {
                "distance" => {
                    self.reject_unknown_kwargs(&kw, &["at"])?;
                    let a = self.get_pos_ident(&pos, 0).ok_or_else(|| {
                        self.err(
                            span,
                            "distance(actor_a, actor_b, at=t) requires two actor names",
                            None,
                        )
                    })?;
                    let b = self.get_pos_ident(&pos, 1).ok_or_else(|| {
                        self.err(
                            span,
                            "distance(actor_a, actor_b, at=t) requires two actor names",
                            None,
                        )
                    })?;
                    let at_s = self.get_kw_num(&kw, "at")?.unwrap_or(0.0);
                    queries.push(InlineQuery::Distance {
                        actor_a: a,
                        actor_b: b,
                        at_s,
                    });
                    Ok(())
                }
                "framing" => {
                    self.reject_unknown_kwargs(&kw, &[])?;
                    let shot = self.get_pos_ident(&pos, 0).ok_or_else(|| {
                        self.err(
                            span,
                            "framing(shot, actor) requires shot and actor names",
                            None,
                        )
                    })?;
                    let actor = self.get_pos_ident(&pos, 1).ok_or_else(|| {
                        self.err(
                            span,
                            "framing(shot, actor) requires shot and actor names",
                            None,
                        )
                    })?;
                    queries.push(InlineQuery::Framing { shot, actor });
                    Ok(())
                }
                other => Err(self.err(
                    span,
                    format!("unknown top-level statement '{other}(...)'"),
                    Some("allowed standalone calls: distance(a, b, at=t), framing(shot, actor)"),
                )),
            },
            _ => Err(self.err(span, "unexpected standalone expression", None)),
        }
    }

    fn apply_stage_op(&self, stage: &mut StageSpec, st: &CallStage) -> Result<(), MisenError> {
        match st.name.as_str() {
            "aspect" => {
                self.reject_unknown_kwargs(&st.kw, &[])?;
                let raw = match st.pos.first().map(|(e, _)| e) {
                    Some(Expr::Aspect(s)) | Some(Expr::String(s)) => s.as_str(),
                    _ => return Err(self.err(
                        st.span,
                        "aspect(...) requires an aspect ratio like 16:9, 9:16, 2.39:1, 4:3, or 1:1",
                        None,
                    )),
                };
                stage.aspect = match raw {
                    "16:9" => AspectRatio::Widescreen16x9,
                    "9:16" => AspectRatio::Vertical9x16,
                    "2.39:1" => AspectRatio::Scope239,
                    "4:3" => AspectRatio::Classic4x3,
                    "1:1" => AspectRatio::Square1x1,
                    _ => {
                        return Err(self.err(
                            st.span,
                            format!("unsupported aspect ratio '{raw}'"),
                            Some("supported: 16:9, 9:16, 2.39:1, 4:3, 1:1"),
                        ))
                    }
                };
                Ok(())
            }
            "light" => {
                self.reject_unknown_kwargs(&st.kw, &["preset", "yaw", "pitch", "soft", "fill"])?;
                self.reject_extra_pos(&st.pos, 0, "light")?;
                if let Some(p) = self.get_kw_ident_or_str(&st.kw, "preset")? {
                    let preset = match p.as_str() {
                        "studio" => LightPreset::Studio,
                        "rembrandt" => LightPreset::Rembrandt,
                        "rim_noir" => LightPreset::RimNoir,
                        "overhead" => LightPreset::Overhead,
                        _ => {
                            return Err(self.err(
                                st.span,
                                format!("unknown light preset '{p}'"),
                                Some("valid presets: studio, rembrandt, rim_noir, overhead"),
                            ))
                        }
                    };
                    stage.light = LightSpec::from_preset(preset);
                }
                if let Some(v) = self.get_kw_num(&st.kw, "yaw")? {
                    stage.light.yaw_deg = v;
                }
                if let Some(v) = self.get_kw_num(&st.kw, "pitch")? {
                    stage.light.pitch_deg = v.clamp(5.0, 89.0);
                }
                if let Some(v) = self.get_kw_num(&st.kw, "soft")? {
                    stage.light.soft = v.clamp(0.0, 1.0);
                }
                if let Some(v) = self.get_kw_num(&st.kw, "fill")? {
                    stage.light.fill = v.clamp(0.0, 1.0);
                }
                Ok(())
            }
            "prop" => {
                self.reject_unknown_kwargs(&st.kw, &["at", "yaw", "scale", "on"])?;
                self.reject_extra_pos(&st.pos, 1, "prop")?;
                let asset = self
                    .get_pos_str(&st.pos, 0)
                    .ok_or_else(|| self.err(st.span, "prop(...) requires an asset string", None))?;
                let at = self.get_kw_vec3(&st.kw, "at")?.unwrap_or(Vec3::ZERO);
                let yaw_deg = self.get_kw_num(&st.kw, "yaw")?.unwrap_or(0.0);
                let scale = self.get_kw_num(&st.kw, "scale")?.unwrap_or(1.0).max(0.01);
                let on = self.get_kw_ident_or_str(&st.kw, "on")?;
                stage.props.push(PropSpec {
                    asset,
                    at,
                    yaw_deg,
                    scale,
                    on,
                });
                Ok(())
            }
            "box" | "wall" => {
                self.reject_unknown_kwargs(&st.kw, &["at", "size", "yaw", "grey"])?;
                self.reject_extra_pos(&st.pos, 0, &st.name)?;
                let at = self
                    .get_kw_vec3(&st.kw, "at")?
                    .unwrap_or(Vec3::new(0.0, 1.0, 0.0));
                let size = self
                    .get_kw_vec3(&st.kw, "size")?
                    .unwrap_or(Vec3::new(1.0, 2.0, 1.0));
                if size.x <= 0.0 || size.y <= 0.0 || size.z <= 0.0 {
                    return Err(self.err(
                        st.span,
                        format!("{} size components must be > 0 (got {:?})", st.name, size),
                        Some("example: box(at=(0, 1.0, 0), size=(1.0, 2.0, 1.0))"),
                    ));
                }
                let yaw_deg = self.get_kw_num(&st.kw, "yaw")?.unwrap_or(0.0);
                let grey = self
                    .get_kw_num(&st.kw, "grey")?
                    .map(|g| g.clamp(0.05, 0.98));
                stage.boxes.push(StageBoxSpec {
                    at,
                    size,
                    yaw_deg,
                    grey,
                });
                Ok(())
            }
            "wind" => {
                self.reject_unknown_kwargs(&st.kw, &["dir", "speed", "gust"])?;
                self.reject_extra_pos(&st.pos, 1, "wind")?;
                if let Some(d) = self.get_kw_vec3(&st.kw, "dir")? {
                    stage.wind.dir = d;
                }
                if let Some(s) = self.get_kw_num(&st.kw, "speed")? {
                    stage.wind.speed = s.clamp(0.0, 20.0);
                } else if let Some((e, sp)) = st.pos.first() {
                    stage.wind.speed = self.eval_num(e, *sp)?.clamp(0.0, 20.0);
                } else if stage.wind.speed == 0.0 {
                    stage.wind.speed = 2.0;
                }
                if let Some(g) = self.get_kw_num(&st.kw, "gust")? {
                    stage.wind.gust = g.clamp(0.0, 1.5);
                }
                Ok(())
            }
            other => Err(self.err(
                st.span,
                format!("unknown stage operator '{other}'"),
                Some("valid stage ops: aspect, light, wind, prop, box/wall"),
            )),
        }
    }

    fn apply_actor_op(&self, actor: &mut ActorSpec, st: &CallStage) -> Result<(), MisenError> {
        match st.name.as_str() {
            "place" => {
                self.reject_unknown_kwargs(
                    &st.kw,
                    &["front_of", "behind", "left_of", "right_of", "dist", "on"],
                )?;
                self.reject_extra_pos(&st.pos, 0, "place")?;
                let dist = self.get_kw_num(&st.kw, "dist")?.unwrap_or(2.0);
                let on_prop = self.get_kw_ident_or_str(&st.kw, "on")?;
                let relation = if let Some(t) = self.get_kw_ident_or_str(&st.kw, "front_of")? {
                    Some((RelationSide::FrontOf, t))
                } else if let Some(t) = self.get_kw_ident_or_str(&st.kw, "behind")? {
                    Some((RelationSide::Behind, t))
                } else if let Some(t) = self.get_kw_ident_or_str(&st.kw, "left_of")? {
                    Some((RelationSide::LeftOf, t))
                } else {
                    self.get_kw_ident_or_str(&st.kw, "right_of")?
                        .map(|t| (RelationSide::RightOf, t))
                };
                actor.place = Some(PlaceSpec {
                    relation,
                    dist,
                    on_prop,
                });
                Ok(())
            }
            "face" => {
                self.reject_unknown_kwargs(&st.kw, &[])?;
                self.reject_extra_pos(&st.pos, 1, "face")?;
                let target = st.pos.first().ok_or_else(|| {
                    self.err(
                        st.span,
                        "face(...) requires a target actor or (x,y,z)",
                        None,
                    )
                })?;
                actor.face = Some(self.eval_target_ref(&target.0, target.1, Anchor::Chest)?);
                Ok(())
            }
            "look_at" => {
                self.reject_unknown_kwargs(&st.kw, &[])?;
                self.reject_extra_pos(&st.pos, 1, "look_at")?;
                let target = st.pos.first().ok_or_else(|| {
                    self.err(
                        st.span,
                        "look_at(...) requires a target actor or (x,y,z)",
                        None,
                    )
                })?;
                actor.look_at = Some(self.eval_target_ref(&target.0, target.1, Anchor::Head)?);
                Ok(())
            }
            "wear" => {
                self.reject_unknown_kwargs(&st.kw, &["grey", "color", "stiffness", "length"])?;
                self.reject_extra_pos(&st.pos, 1, "wear")?;
                let raw_kind = self
                    .get_pos_str(&st.pos, 0)
                    .or_else(|| self.get_pos_ident(&st.pos, 0))
                    .ok_or_else(|| {
                        self.err(
                            st.span,
                            "wear(...) requires a garment preset name: cloak, skirt, or ribbon",
                            Some("example: | wear(\"cloak\", color=\"crimson\")"),
                        )
                    })?;
                let kind = match raw_kind.as_str() {
                    "cloak" | "cape" => GarmentKind::Cloak,
                    "skirt" | "dress" => GarmentKind::Skirt,
                    "ribbon" | "sash" => GarmentKind::Ribbon,
                    other => {
                        return Err(self.err(
                            st.span,
                            format!("unknown garment preset '{other}'"),
                            Some("supported garments: cloak, skirt, ribbon"),
                        ))
                    }
                };
                let mut g = GarmentSpec::with_defaults(kind);
                if let Some(v) = self.get_kw_num(&st.kw, "grey")? {
                    g.grey = v.clamp(0.08, 0.98);
                }
                if let Some(rgb) = self.get_kw_color(&st.kw, "color")? {
                    g.color = Some(rgb);
                }
                if let Some(v) = self.get_kw_num(&st.kw, "stiffness")? {
                    g.stiffness = v.clamp(0.2, 4.0);
                }
                if let Some(v) = self.get_kw_num(&st.kw, "length")? {
                    g.length = v.clamp(0.4, 1.5);
                }
                actor.garments.push(g);
                Ok(())
            }
            "equip" => {
                self.reject_unknown_kwargs(&st.kw, &["hand", "grip", "offset", "rot"])?;
                self.reject_extra_pos(&st.pos, 1, "equip")?;
                let asset = self.get_pos_str(&st.pos, 0).ok_or_else(|| {
                    self.err(st.span, "equip(...) requires a prop asset string", None)
                })?;
                let hand = match self.get_kw_ident_or_str(&st.kw, "hand")?.as_deref() {
                    Some("left") => HandSide::Left,
                    Some("right") | None => HandSide::Right,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid hand '{other}'"),
                            Some("use hand=right or hand=left"),
                        ))
                    }
                };
                let grip = match self.get_kw_ident_or_str(&st.kw, "grip")?.as_deref() {
                    Some("two_hand") => GripKind::TwoHand,
                    Some("one_hand") | None => GripKind::OneHand,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid grip '{other}'"),
                            Some("use grip=one_hand or grip=two_hand"),
                        ))
                    }
                };
                let offset = self.get_kw_vec3(&st.kw, "offset")?.unwrap_or(Vec3::ZERO);
                let rot_deg = self.get_kw_vec3(&st.kw, "rot")?.unwrap_or(Vec3::ZERO);
                actor.equips.push(EquipSpec {
                    asset,
                    hand,
                    grip,
                    offset,
                    rot_deg,
                });
                Ok(())
            }
            "tint" => {
                self.reject_unknown_kwargs(&st.kw, &["body", "joint", "prop"])?;
                self.reject_extra_pos(&st.pos, 0, "tint")?;
                if let Some(b) = self.get_kw_num(&st.kw, "body")? {
                    actor.tint.body = b.clamp(0.05, 0.98);
                }
                if let Some(j) = self.get_kw_num(&st.kw, "joint")? {
                    actor.tint.joint = j.clamp(0.05, 0.98);
                }
                if let Some(p) = self.get_kw_ident_or_str(&st.kw, "prop")? {
                    actor.tint.prop_mode = match p.as_str() {
                        "keep" => PropTintMode::Keep,
                        "clay" => PropTintMode::Clay,
                        _ => {
                            return Err(self.err(
                                st.span,
                                format!("invalid tint prop mode '{p}'"),
                                Some("use prop=keep or prop=clay"),
                            ))
                        }
                    };
                }
                Ok(())
            }
            "act" => {
                self.reject_unknown_kwargs(
                    &st.kw,
                    &[
                        "dur",
                        "t",
                        "blend",
                        "speed",
                        "root",
                        "loop",
                        "clip_in",
                        "clip_out",
                        "mirror",
                        "hand_pose",
                    ],
                )?;
                self.reject_extra_pos(&st.pos, 1, "act")?;
                let clip = self.get_pos_str(&st.pos, 0).ok_or_else(|| {
                    self.err(
                        st.span,
                        "act(...) requires a motion clip name or file:// path",
                        None,
                    )
                })?;
                let dur = self.get_kw_num(&st.kw, "dur")?.unwrap_or(2.0).max(0.05);
                let t_start = if self.is_kw_ident(&st.kw, "t", "auto") {
                    None
                } else {
                    self.get_kw_num(&st.kw, "t")?
                };
                let blend = self
                    .get_kw_num(&st.kw, "blend")?
                    .unwrap_or(0.2)
                    .clamp(0.0, dur * 0.45);
                let speed = self.get_kw_num(&st.kw, "speed")?.unwrap_or(1.0).max(0.05);
                let root = match self.get_kw_ident_or_str(&st.kw, "root")?.as_deref() {
                    Some("keep_xz") | None => RootMode::KeepXz,
                    Some("in_place") => RootMode::InPlace,
                    Some("reset") => RootMode::Reset,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid root mode '{other}'"),
                            Some("use root=keep_xz, root=in_place, or root=reset"),
                        ))
                    }
                };
                let looped = self.get_kw_bool(&st.kw, "loop")?.unwrap_or(false);
                let clip_in = self.get_kw_num(&st.kw, "clip_in")?.unwrap_or(0.0).max(0.0);
                let clip_out = self.get_kw_num(&st.kw, "clip_out")?;
                if let Some(co) = clip_out {
                    if co <= clip_in {
                        return Err(self.err(
                            st.span,
                            format!("clip_out ({co}) must be greater than clip_in ({clip_in})"),
                            None,
                        ));
                    }
                }
                let mirror = self.get_kw_bool(&st.kw, "mirror")?.unwrap_or(false);
                let hand_pose = match self.get_kw_ident_or_str(&st.kw, "hand_pose")?.as_deref() {
                    Some("relaxed") | None => HandPose::Relaxed,
                    Some("dance") => HandPose::Dance,
                    Some("fist") => HandPose::Fist,
                    Some("sword_finger") => HandPose::SwordFinger,
                    Some("open") => HandPose::Open,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid hand_pose '{other}'"),
                            Some("use hand_pose=relaxed, dance, fist, sword_finger, or open"),
                        ))
                    }
                };
                actor.timeline.push(ActorOp::Act {
                    clip,
                    dur,
                    t_start,
                    blend,
                    speed,
                    root,
                    looped,
                    clip_in,
                    clip_out,
                    mirror,
                    hand_pose,
                });
                Ok(())
            }
            "hold" => {
                self.reject_unknown_kwargs(&st.kw, &["dur"])?;
                self.reject_extra_pos(&st.pos, 1, "hold")?;
                let dur = if let Some(v) = self.get_kw_num(&st.kw, "dur")? {
                    v
                } else if let Some((e, sp)) = st.pos.first() {
                    self.eval_num(e, *sp)?
                } else {
                    1.0
                }
                .max(0.05);
                actor.timeline.push(ActorOp::Hold { dur });
                Ok(())
            }
            "wait" => {
                self.reject_unknown_kwargs(&st.kw, &["dur"])?;
                self.reject_extra_pos(&st.pos, 1, "wait")?;
                let dur = if let Some(v) = self.get_kw_num(&st.kw, "dur")? {
                    v
                } else if let Some((e, sp)) = st.pos.first() {
                    self.eval_num(e, *sp)?
                } else {
                    1.0
                }
                .max(0.05);
                actor.timeline.push(ActorOp::Wait { dur });
                Ok(())
            }
            "move_to" => {
                self.reject_unknown_kwargs(&st.kw, &["at", "dur", "facing", "ease"])?;
                self.reject_extra_pos(&st.pos, 0, "move_to")?;
                let at = self
                    .get_kw_vec3(&st.kw, "at")?
                    .ok_or_else(|| self.err(st.span, "move_to(...) requires at=(x,y,z)", None))?;
                let dur = self.get_kw_num(&st.kw, "dur")?.unwrap_or(1.5).max(0.05);
                let facing_deg = if self.is_kw_ident(&st.kw, "facing", "auto") {
                    None
                } else {
                    self.get_kw_num(&st.kw, "facing")?
                };
                let ease = self.parse_ease_kw(&st.kw, st.span)?;
                actor.timeline.push(ActorOp::MoveTo {
                    at,
                    dur,
                    facing_deg,
                    ease,
                });
                Ok(())
            }
            other => Err(self.err(
                st.span,
                format!("unknown actor operator '{other}'"),
                Some(
                    "valid actor ops: place, face, look_at, wear, equip, tint, act, hold, wait, move_to",
                ),
            )),
        }
    }

    fn parse_camera_move(&self, st: &CallStage) -> Result<CameraMove, MisenError> {
        match st.name.as_str() {
            "frame" => {
                self.reject_unknown_kwargs(&st.kw, &["shot", "side", "angle", "rule", "pitch"])?;
                self.reject_extra_pos(&st.pos, 1, "frame")?;
                let shot_str = self.get_kw_ident_or_str(&st.kw, "shot")?;
                let shot = self.parse_shot_size(shot_str.as_deref().unwrap_or("ms"), st.span)?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "frame(target, shot=...) requires a target actor", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, shot.default_anchor())?;
                let side = match self.get_kw_ident_or_str(&st.kw, "side")?.as_deref() {
                    Some("front") | None => FrameSide::Front,
                    Some("front_left") => FrameSide::FrontLeft,
                    Some("front_right") => FrameSide::FrontRight,
                    Some("left") => FrameSide::Left,
                    Some("right") => FrameSide::Right,
                    Some("back") => FrameSide::Back,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid frame side '{other}'"),
                            Some("valid sides: front, front_left, front_right, left, right, back"),
                        ))
                    }
                };
                let angle = match self.get_kw_ident_or_str(&st.kw, "angle")?.as_deref() {
                    Some("eye") | None => CameraAngle::Eye,
                    Some("low") => CameraAngle::Low,
                    Some("high") => CameraAngle::High,
                    Some("birds_eye") => CameraAngle::BirdsEye,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid camera angle '{other}'"),
                            Some("valid angles: eye, low, high, birds_eye"),
                        ))
                    }
                };
                let rule = match self.get_kw_ident_or_str(&st.kw, "rule")?.as_deref() {
                    Some("center") | None => ComposeRule::Center,
                    Some("thirds_left") => ComposeRule::ThirdsLeft,
                    Some("thirds_right") => ComposeRule::ThirdsRight,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid compose rule '{other}'"),
                            Some("valid rules: center, thirds_left, thirds_right"),
                        ))
                    }
                };
                let pitch_override = self.get_kw_num(&st.kw, "pitch")?;
                Ok(CameraMove::Frame {
                    target,
                    shot,
                    side,
                    angle,
                    rule,
                    pitch_override,
                })
            }
            "static" => {
                self.reject_unknown_kwargs(&st.kw, &["at", "look"])?;
                self.reject_extra_pos(&st.pos, 0, "static")?;
                let at = self
                    .get_kw_vec3(&st.kw, "at")?
                    .unwrap_or(Vec3::new(0.0, 1.5, 3.5));
                let look = self
                    .get_kw_expr(&st.kw, "look")
                    .map(|(e, sp)| self.eval_target_ref(e, sp, Anchor::Chest))
                    .transpose()?
                    .unwrap_or(TargetRef::Point(Vec3::new(0.0, 1.0, 0.0)));
                Ok(CameraMove::Static { at, look })
            }
            "track" | "follow" => {
                self.reject_unknown_kwargs(&st.kw, &["offset", "lag"])?;
                self.reject_extra_pos(&st.pos, 1, &st.name)?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "track(target, offset=...) requires a target", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, Anchor::Chest)?;
                let offset = self
                    .get_kw_vec3(&st.kw, "offset")?
                    .unwrap_or(Vec3::new(2.4, 1.35, 3.0));
                let lag = self.get_kw_num(&st.kw, "lag")?.unwrap_or(0.0).max(0.0);
                Ok(CameraMove::Track { target, offset, lag })
            }
            "orbit" => {
                self.reject_unknown_kwargs(&st.kw, &["r", "yaw", "h"])?;
                self.reject_extra_pos(&st.pos, 1, "orbit")?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "orbit(target, r=..., yaw=a..b, h=...) requires a target", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, Anchor::Chest)?;
                let radius = self.get_kw_num(&st.kw, "r")?.unwrap_or(3.6).max(0.3);
                let yaw = self
                    .get_kw_range(&st.kw, "yaw")?
                    .unwrap_or(RangeVal { start: -30.0, end: 60.0 });
                let height = self.get_kw_num(&st.kw, "h")?.unwrap_or(1.3);
                Ok(CameraMove::Orbit {
                    target,
                    radius,
                    yaw,
                    height,
                })
            }
            "push" | "dolly" => {
                self.reject_unknown_kwargs(&st.kw, &["from", "to", "ease"])?;
                self.reject_extra_pos(&st.pos, 1, &st.name)?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "push(target, from=..., to=...) requires a target", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, Anchor::Chest)?;
                let from = self
                    .get_kw_vec3(&st.kw, "from")?
                    .unwrap_or(Vec3::new(2.2, 1.4, 2.8));
                let to = self
                    .get_kw_vec3(&st.kw, "to")?
                    .unwrap_or(Vec3::new(1.1, 1.4, 1.6));
                let ease = self.parse_ease_kw(&st.kw, st.span)?;
                Ok(CameraMove::Push {
                    target,
                    from,
                    to,
                    ease,
                })
            }
            "truck" => {
                self.reject_unknown_kwargs(&st.kw, &["lateral", "dist", "h"])?;
                self.reject_extra_pos(&st.pos, 1, "truck")?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "truck(target, lateral=a..b, dist=...) requires a target", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, Anchor::Chest)?;
                let lateral = self
                    .get_kw_range(&st.kw, "lateral")?
                    .unwrap_or(RangeVal { start: -2.0, end: 2.0 });
                let dist = self.get_kw_num(&st.kw, "dist")?.unwrap_or(3.2).max(0.3);
                let height = self.get_kw_num(&st.kw, "h")?.unwrap_or(1.35);
                Ok(CameraMove::Truck {
                    target,
                    lateral,
                    dist,
                    height,
                })
            }
            "crane" | "jib" => {
                self.reject_unknown_kwargs(&st.kw, &["h", "dist", "yaw"])?;
                self.reject_extra_pos(&st.pos, 1, &st.name)?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "crane(target, h=a..b, dist=...) requires a target", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, Anchor::Chest)?;
                let height = self
                    .get_kw_range(&st.kw, "h")?
                    .unwrap_or(RangeVal { start: 0.8, end: 3.2 });
                let dist = self.get_kw_num(&st.kw, "dist")?.unwrap_or(3.8).max(0.3);
                let yaw = self
                    .get_kw_range(&st.kw, "yaw")?
                    .unwrap_or_else(|| RangeVal::constant(0.0));
                Ok(CameraMove::Crane {
                    target,
                    height,
                    dist,
                    yaw,
                })
            }
            "pan" => {
                self.reject_unknown_kwargs(&st.kw, &["at", "yaw", "pitch"])?;
                self.reject_extra_pos(&st.pos, 0, "pan")?;
                let at = self
                    .get_kw_vec3(&st.kw, "at")?
                    .unwrap_or(Vec3::new(0.0, 1.5, 3.5));
                let yaw = self
                    .get_kw_range(&st.kw, "yaw")?
                    .unwrap_or(RangeVal { start: -25.0, end: 25.0 });
                let pitch = self.get_kw_num(&st.kw, "pitch")?.unwrap_or(0.0);
                Ok(CameraMove::Pan { at, yaw, pitch })
            }
            "tilt" => {
                self.reject_unknown_kwargs(&st.kw, &["at", "pitch", "yaw"])?;
                self.reject_extra_pos(&st.pos, 0, "tilt")?;
                let at = self
                    .get_kw_vec3(&st.kw, "at")?
                    .unwrap_or(Vec3::new(0.0, 1.5, 3.5));
                let pitch = self
                    .get_kw_range(&st.kw, "pitch")?
                    .unwrap_or(RangeVal { start: -20.0, end: 20.0 });
                let yaw = self.get_kw_num(&st.kw, "yaw")?.unwrap_or(0.0);
                Ok(CameraMove::Tilt { at, pitch, yaw })
            }
            "ots" => {
                self.reject_unknown_kwargs(&st.kw, &["over", "look", "side", "dist", "h"])?;
                self.reject_extra_pos(&st.pos, 0, "ots")?;
                let over = self.get_kw_ident_or_str(&st.kw, "over")?.ok_or_else(|| {
                    self.err(st.span, "ots(...) requires over=<actor>", None)
                })?;
                let look = self.get_kw_ident_or_str(&st.kw, "look")?.ok_or_else(|| {
                    self.err(st.span, "ots(...) requires look=<actor>", None)
                })?;
                let side = match self.get_kw_ident_or_str(&st.kw, "side")?.as_deref() {
                    Some("left") => HandSide::Left,
                    Some("right") | None => HandSide::Right,
                    Some(other) => {
                        return Err(self.err(
                            st.span,
                            format!("invalid ots side '{other}'"),
                            Some("use side=right or side=left"),
                        ))
                    }
                };
                let dist = self.get_kw_num(&st.kw, "dist")?.unwrap_or(1.8).max(0.5);
                let height = self.get_kw_num(&st.kw, "h")?.unwrap_or(1.55);
                Ok(CameraMove::Ots {
                    over,
                    look,
                    side,
                    dist,
                    height,
                })
            }
            "dolly_zoom" => {
                self.reject_unknown_kwargs(&st.kw, &["shot", "lens"])?;
                self.reject_extra_pos(&st.pos, 1, "dolly_zoom")?;
                let shot_str = self.get_kw_ident_or_str(&st.kw, "shot")?;
                let shot = self.parse_shot_size(shot_str.as_deref().unwrap_or("ms"), st.span)?;
                let t = st.pos.first().ok_or_else(|| {
                    self.err(st.span, "dolly_zoom(target, shot=..., lens=a..b) requires a target", None)
                })?;
                let target = self.eval_target_ref(&t.0, t.1, shot.default_anchor())?;
                let lens = self
                    .get_kw_range(&st.kw, "lens")?
                    .unwrap_or(RangeVal { start: 28.0, end: 85.0 });
                Ok(CameraMove::DollyZoom { target, shot, lens })
            }
            "whip" => {
                self.reject_unknown_kwargs(&st.kw, &["from", "to", "at", "ease"])?;
                self.reject_extra_pos(&st.pos, 0, "whip")?;
                let (fe, fsp) = self.get_kw_expr(&st.kw, "from").ok_or_else(|| {
                    self.err(st.span, "whip(...) requires from=<target>", None)
                })?;
                let (te, tsp) = self.get_kw_expr(&st.kw, "to").ok_or_else(|| {
                    self.err(st.span, "whip(...) requires to=<target>", None)
                })?;
                let from = self.eval_target_ref(fe, fsp, Anchor::Chest)?;
                let to = self.eval_target_ref(te, tsp, Anchor::Chest)?;
                let at = self
                    .get_kw_vec3(&st.kw, "at")?
                    .unwrap_or(Vec3::new(0.0, 1.5, 3.8));
                let ease = self.parse_ease_kw(&st.kw, st.span)?;
                Ok(CameraMove::Whip { from, to, at, ease })
            }
            other => Err(self.err(
                st.span,
                format!("unknown shot/camera operator '{other}'"),
                Some("valid moves: frame, static, track, orbit, push/dolly, truck, crane/jib, pan, tilt, ots, dolly_zoom, whip"),
            )),
        }
    }

    fn parse_shot_size(&self, s: &str, span: Span) -> Result<ShotSize, MisenError> {
        match s {
            "ews" | "extreme_wide" => Ok(ShotSize::Ews),
            "ws" | "wide" => Ok(ShotSize::Ws),
            "mls" | "cowboy" => Ok(ShotSize::Mls),
            "ms" | "medium" => Ok(ShotSize::Ms),
            "mcu" | "medium_cu" => Ok(ShotSize::Mcu),
            "cu" | "close_up" => Ok(ShotSize::Cu),
            "ecu" | "extreme_cu" => Ok(ShotSize::Ecu),
            _ => Err(self.err(
                span,
                format!("unknown shot size '{s}'"),
                Some(
                    "valid shot sizes: ews, ws/wide, mls/cowboy, ms/medium, mcu, cu/close_up, ecu",
                ),
            )),
        }
    }

    fn parse_ease_kw(
        &self,
        kw: &[(String, Expr, Span)],
        span: Span,
    ) -> Result<EaseKind, MisenError> {
        match self.get_kw_ident_or_str(kw, "ease")?.as_deref() {
            Some("smooth") | None => Ok(EaseKind::Smooth),
            Some("linear") => Ok(EaseKind::Linear),
            Some("in") => Ok(EaseKind::In),
            Some("out") => Ok(EaseKind::Out),
            Some("in_out") => Ok(EaseKind::InOut),
            Some(other) => Err(self.err(
                span,
                format!("unknown ease '{other}'"),
                Some("valid ease values: smooth, linear, in, out, in_out"),
            )),
        }
    }

    fn eval_target_ref(
        &self,
        e: &Expr,
        span: Span,
        default_anchor: Anchor,
    ) -> Result<TargetRef, MisenError> {
        match e {
            Expr::Ident(actor) => Ok(TargetRef::ActorAnchor {
                actor: actor.clone(),
                anchor: default_anchor,
            }),
            Expr::Anchor(actor, anchor_str) => {
                let anchor = match anchor_str.as_str() {
                    "head" => Anchor::Head,
                    "chest" => Anchor::Chest,
                    "pelvis" => Anchor::Pelvis,
                    "hand_r" => Anchor::HandR,
                    "hand_l" => Anchor::HandL,
                    "feet" => Anchor::Feet,
                    other => {
                        return Err(self.err(
                            span,
                            format!("unknown anchor '{other}' on '{actor}'"),
                            Some("valid anchors: head, chest, pelvis, hand_r, hand_l, feet"),
                        ))
                    }
                };
                Ok(TargetRef::ActorAnchor {
                    actor: actor.clone(),
                    anchor,
                })
            }
            Expr::Tuple(_) => Ok(TargetRef::Point(self.eval_vec3(e, span)?)),
            _ => Err(self.err(
                span,
                "expected actor name, actor.anchor, or (x,y,z) tuple",
                None,
            )),
        }
    }

    fn eval_num(&self, e: &Expr, span: Span) -> Result<f32, MisenError> {
        match e {
            Expr::Number(n) if n.is_finite() => Ok(*n),
            Expr::Number(_) => Err(self.err(span, "non-finite numeric value (NaN/Inf)", None)),
            Expr::Ident(name) => Err(self.err(
                span,
                format!("undefined numeric variable '{name}'"),
                Some("define numeric constants before using them"),
            )),
            _ => Err(self.err(span, "expected numeric value", None)),
        }
    }

    fn eval_speed(&self, e: &Expr, span: Span) -> Result<SpeedRamp, MisenError> {
        match e {
            Expr::Number(n) => Ok(SpeedRamp::Constant(*n)),
            Expr::Range2(a, b) => Ok(SpeedRamp::Two(*a, *b)),
            Expr::Range3(a, b, c) => Ok(SpeedRamp::Three(*a, *b, *c)),
            _ => Err(self.err(span, "expected speed scalar or a..b / a..b..c range", None)),
        }
    }

    fn eval_vec3(&self, e: &Expr, span: Span) -> Result<Vec3, MisenError> {
        if let Expr::Tuple(items) = e {
            if items.len() == 3 {
                return Ok(Vec3::new(
                    self.eval_num(&items[0], span)?,
                    self.eval_num(&items[1], span)?,
                    self.eval_num(&items[2], span)?,
                ));
            }
        }
        Err(self.err(span, "expected 3D vector tuple (x, y, z)", None))
    }

    fn get_kw_expr<'a>(
        &self,
        kw: &'a [(String, Expr, Span)],
        name: &str,
    ) -> Option<(&'a Expr, Span)> {
        kw.iter()
            .find(|(k, _, _)| k == name)
            .map(|(_, e, sp)| (e, *sp))
    }

    fn get_kw_num(
        &self,
        kw: &[(String, Expr, Span)],
        name: &str,
    ) -> Result<Option<f32>, MisenError> {
        match self.get_kw_expr(kw, name) {
            Some((e, sp)) => Ok(Some(self.eval_num(e, sp)?)),
            None => Ok(None),
        }
    }

    fn get_kw_range(
        &self,
        kw: &[(String, Expr, Span)],
        name: &str,
    ) -> Result<Option<RangeVal>, MisenError> {
        match self.get_kw_expr(kw, name) {
            Some((Expr::Number(n), _)) => Ok(Some(RangeVal::constant(*n))),
            Some((Expr::Range2(a, b), _)) => Ok(Some(RangeVal { start: *a, end: *b })),
            Some((_, sp)) => {
                Err(self.err(sp, format!("'{name}' expects a number or a..b range"), None))
            }
            None => Ok(None),
        }
    }

    fn get_kw_vec3(
        &self,
        kw: &[(String, Expr, Span)],
        name: &str,
    ) -> Result<Option<Vec3>, MisenError> {
        match self.get_kw_expr(kw, name) {
            Some((e, sp)) => Ok(Some(self.eval_vec3(e, sp)?)),
            None => Ok(None),
        }
    }

    fn get_kw_color(
        &self,
        kw: &[(String, Expr, Span)],
        name: &str,
    ) -> Result<Option<[f32; 3]>, MisenError> {
        let Some((expr, sp)) = self.get_kw_expr(kw, name) else {
            return Ok(None);
        };
        match expr {
            Expr::Tuple(elems) if elems.len() == 3 => {
                let r = self.eval_num(&elems[0], sp)?;
                let g = self.eval_num(&elems[1], sp)?;
                let b = self.eval_num(&elems[2], sp)?;
                let scale = if r > 1.0 || g > 1.0 || b > 1.0 {
                    1.0 / 255.0
                } else {
                    1.0
                };
                Ok(Some([
                    (r * scale).clamp(0.02, 0.98),
                    (g * scale).clamp(0.02, 0.98),
                    (b * scale).clamp(0.02, 0.98),
                ]))
            }
            Expr::Ident(s) | Expr::String(s) => {
                let parsed = parse_color_name_or_hex(s).ok_or_else(|| {
                    self.err(
                        sp,
                        format!("invalid color '{s}'"),
                        Some("use hex like \"#c83e4d\", RGB tuple (0.78, 0.24, 0.30), or preset name (crimson, teal, indigo, emerald, gold, plum, ivory, charcoal)"),
                    )
                })?;
                Ok(Some(parsed))
            }
            _ => Err(self.err(
                sp,
                format!("'{name}' expects a hex string, color name, or (r, g, b) tuple"),
                Some("example: color=\"#c83e4d\" or color=crimson or color=(0.76, 0.16, 0.20)"),
            )),
        }
    }

    fn get_kw_bool(
        &self,
        kw: &[(String, Expr, Span)],
        name: &str,
    ) -> Result<Option<bool>, MisenError> {
        match self.get_kw_expr(kw, name) {
            Some((Expr::Bool(b), _)) => Ok(Some(*b)),
            Some((_, sp)) => Err(self.err(sp, format!("'{name}' expects true or false"), None)),
            None => Ok(None),
        }
    }

    fn is_kw_ident(&self, kw: &[(String, Expr, Span)], name: &str, expected: &str) -> bool {
        matches!(
            self.get_kw_expr(kw, name).map(|(e, _)| e),
            Some(Expr::Ident(s)) | Some(Expr::String(s)) if s == expected
        )
    }

    fn get_kw_ident_or_str(
        &self,
        kw: &[(String, Expr, Span)],
        name: &str,
    ) -> Result<Option<String>, MisenError> {
        match self.get_kw_expr(kw, name) {
            Some((Expr::Ident(s), _)) | Some((Expr::String(s), _)) => Ok(Some(s.clone())),
            Some((_, sp)) => Err(self.err(
                sp,
                format!("'{name}' expects an identifier or string"),
                None,
            )),
            None => Ok(None),
        }
    }

    fn get_pos_str(&self, pos: &[(Expr, Span)], idx: usize) -> Option<String> {
        match pos.get(idx).map(|(e, _)| e) {
            Some(Expr::String(s)) => Some(s.clone()),
            _ => None,
        }
    }

    fn get_pos_ident(&self, pos: &[(Expr, Span)], idx: usize) -> Option<String> {
        match pos.get(idx).map(|(e, _)| e) {
            Some(Expr::Ident(s)) | Some(Expr::String(s)) => Some(s.clone()),
            _ => None,
        }
    }

    fn reject_extra_pos(
        &self,
        pos: &[(Expr, Span)],
        max_pos: usize,
        op_name: &str,
    ) -> Result<(), MisenError> {
        if let Some((_, sp)) = pos.get(max_pos) {
            return Err(self.err(
                *sp,
                format!("unexpected positional argument in {op_name}(...)"),
                Some("pass options as keyword arguments (e.g. name=value); run `misen spec` for syntax"),
            ));
        }
        Ok(())
    }

    fn reject_unknown_kwargs(
        &self,
        kw: &[(String, Expr, Span)],
        allowed: &[&str],
    ) -> Result<(), MisenError> {
        for (k, _, sp) in kw {
            if !allowed.contains(&k.as_str()) {
                let hint = if allowed.is_empty() {
                    "this operator accepts no keyword arguments".to_string()
                } else {
                    format!("allowed kwargs here: {}", allowed.join(", "))
                };
                return Err(self.err(*sp, format!("unknown keyword argument '{k}'"), Some(&hint)));
            }
        }
        Ok(())
    }
}

fn parse_color_name_or_hex(raw: &str) -> Option<[f32; 3]> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_rgb(hex);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "crimson" | "red" => Some([0.58, 0.17, 0.19]),
        "scarlet" | "vermilion" => Some([0.68, 0.19, 0.15]),
        "rose" | "coral" => Some([0.68, 0.30, 0.34]),
        "teal" | "cyan" => Some([0.10, 0.38, 0.48]),
        "indigo" | "navy" => Some([0.15, 0.21, 0.40]),
        "cobalt" | "blue" => Some([0.16, 0.32, 0.58]),
        "emerald" | "jade" | "green" => Some([0.13, 0.39, 0.29]),
        "gold" | "ochre" | "yellow" => Some([0.68, 0.50, 0.19]),
        "amber" | "orange" => Some([0.70, 0.34, 0.14]),
        "plum" | "violet" | "purple" => Some([0.36, 0.18, 0.42]),
        "ivory" | "cream" => Some([0.84, 0.80, 0.73]),
        "charcoal" | "ink" | "black" => Some([0.14, 0.15, 0.17]),
        "silver" | "white" => Some([0.82, 0.83, 0.85]),
        other => parse_hex_rgb(other),
    }
}

fn parse_hex_rgb(hex: &str) -> Option<[f32; 3]> {
    if !hex.is_ascii() {
        return None;
    }
    let bytes = hex.as_bytes();
    let (r, g, b) = match bytes.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            ((r << 4) | r, (g << 4) | g, (b << 4) | b)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b)
        }
        _ => return None,
    };
    Some([
        (r as f32 / 255.0).clamp(0.02, 0.98),
        (g as f32 / 255.0).clamp(0.02, 0.98),
        (b as f32 / 255.0).clamp(0.02, 0.98),
    ])
}
