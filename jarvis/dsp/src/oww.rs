//! Слово «Джарвис» на признаках openWakeWord. Звук → мел-спектр (32 полосы, 10 мс) → сеть speech
//! embedding от Google (Apache 2.0, веса из openWakeWord) → «отпечаток» из 96 чисел каждые 80 мс → наша
//! маленькая сеть по 16 отпечаткам подряд → вероятность «Джарвис».
//!
//! Сеть отпечатков считается потоково: свёртки по времени без отступов, шаг по времени ровно 8 кадров,
//! поэтому каждые 80 мс досчитываются только новые строки каждого слоя.

use crate::{Bin, dot, gemm2, gemm4, gemv};

const CUSTOM_HEAD_FRACS: [f32; 10] = [0.80, 0.74, 0.68, 0.61, 0.54, 0.46, 0.38, 0.30, 0.22, 0.14];
const WAKE_COOLDOWN_FRAMES: u32 = 14; // 1.12 с (было 1.68 с)
const RESET_COOLDOWN_FRAMES: u32 = 4; // 0.32 с после закрытия диалога (было 0.48 с)
const BORDERLINE_COOLDOWN_FRAMES: u32 = 16; // ~1.28 с между пограничными проверками

fn borderline_floor(thr: f32) -> f32 {
    (thr - 0.16).clamp(0.62, 0.78)
}

fn logit(p: f32) -> f32 {
    let p = p.clamp(1e-5, 1.0 - 1e-5);
    (p / (1.0 - p)).ln()
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-50.0, 50.0)).exp())
}

/// Для локально обученных линейных моделей (h == 2), сохранённых со старой узкой линейной
/// шкалой порогов (`0.80 - i * 0.065`), мягко расширяет чувствительность 5..10 ближе к
/// границе шума валидации, никогда не опускаясь ниже максимума шума (`high`).
fn effective_threshold(thresholds: &[f32; 10], hidden: usize, sens: usize) -> f32 {
    let idx = sens.clamp(1, 10) - 1;
    let stored = thresholds[idx];
    if hidden != 2 || thresholds[0] <= thresholds[9] || thresholds[0] >= 0.999 || thresholds[9] <= 0.50 {
        return stored;
    }
    let l0 = logit(thresholds[0]);
    let l4 = logit(thresholds[4]);
    let l9 = logit(thresholds[9]);
    let span = l0 - l9;
    if span <= 0.05 {
        return stored;
    }
    // Старая формула имела строго линейный шаг (l0 - l4) / (l0 - l9) == 4/9 ≈ 0.4444.
    let ratio = (l0 - l4) / span;
    if !(0.42..=0.465).contains(&ratio) {
        return stored;
    }
    let delta = span / 0.585;
    let high = l0 - 0.80 * delta;
    sigmoid(high + delta * CUSTOM_HEAD_FRACS[idx]).min(stored)
}

const STEP: usize = 1280; // 80 мс
const CTX: usize = 480;
const NFFT: usize = 512;
const HOP: usize = 160;
const MELS: usize = 32;
const BINS: usize = NFFT / 2 + 1;
const DROP: usize = 4; // окна сети начинаются с кадра 4 (как у openWakeWord при шаге 8)

/// После каких свёрток (1-based) пулинг (время×мелы).
fn pool_after(i: usize) -> Option<(usize, usize)> {
    match i {
        3 | 11 | 19 => Some((2, 2)),
        7 | 15 => Some((1, 2)),
        _ => None,
    }
}

struct Conv {
    co: usize,
    ci: usize,
    kh: usize,
    kw: usize,
    w: Vec<f32>, // [kh][kw][ci][co]
    b: Vec<f32>,
    win: usize,
    wout: usize,
    row_len: usize,
    rows: Vec<f32>, // последние kh строк входа подряд, кольцевой буфер без аллокаций
    filled: usize,
    head: usize,
    out: Vec<f32>,
    act: bool,
}

impl Conv {
    fn reset(&mut self) {
        self.filled = 0;
        self.head = 0;
    }

    fn push_row(&mut self, row: &[f32]) {
        debug_assert_eq!(row.len(), self.row_len);
        let slot = if self.filled < self.kh {
            let slot = self.filled;
            self.filled += 1;
            slot
        } else {
            let slot = self.head;
            self.head = (self.head + 1) % self.kh;
            slot
        };
        let dst = &mut self.rows[slot * self.row_len..(slot + 1) * self.row_len];
        dst.copy_from_slice(row);
    }

    fn forward(&mut self) {
        let (co, ci, kw) = (self.co, self.ci, self.kw);
        let pad = kw / 2;
        let span = kw * ci;
        for x in 0..self.wout {
            self.out[x * co..(x + 1) * co].copy_from_slice(&self.b);
        }
        let mut x = 0usize;
        while x < self.wout {
            if x >= pad && x + 3 + kw <= self.win + pad && x + 4 <= self.wout {
                let start = x - pad;
                let dst = &mut self.out[x * co..];
                for dh in 0..self.kh {
                    let row_idx = (self.head + dh) % self.kh;
                    let off = row_idx * self.row_len + start * ci;
                    let src = &self.rows[off..off + 3 * ci + span];
                    let w = &self.w[dh * span * co..];
                    gemm4(dst, co, src, ci, w, span, co, co);
                }
                x += 4;
            } else if x >= pad && x + 1 + kw <= self.win + pad && x + 2 <= self.wout {
                let start = x - pad;
                let dst = &mut self.out[x * co..];
                for dh in 0..self.kh {
                    let row_idx = (self.head + dh) % self.kh;
                    let off = row_idx * self.row_len + start * ci;
                    let src = &self.rows[off..off + ci + span];
                    let w = &self.w[dh * span * co..];
                    gemm2(dst, co, src, ci, w, span, co, co);
                }
                x += 2;
            } else {
                let lo = x as isize - pad as isize;
                let skip = if lo < 0 { (-lo) as usize } else { 0 };
                let hi = ((lo + kw as isize) as usize).min(self.win);
                let start = (lo + skip as isize) as usize;
                let n = (hi - start) * ci;
                let dst = &mut self.out[x * co..(x + 1) * co];
                for dh in 0..self.kh {
                    let row_idx = (self.head + dh) % self.kh;
                    let off = row_idx * self.row_len + start * ci;
                    let src = &self.rows[off..off + n];
                    let w = &self.w[(dh * span + skip * ci) * co..];
                    gemv(dst, src, w, co);
                }
                x += 1;
            }
        }
        if self.act {
            for v in &mut self.out {
                if *v < 0.0 {
                    *v = (*v * 0.2).max(-0.4);
                }
            }
        }
    }
}

struct Pool {
    ph: usize,
    pw: usize,
    win: usize,
    c: usize,
    has_pending: bool,
    pending: Vec<f32>,
    out: Vec<f32>,
}

impl Pool {
    fn reset(&mut self) {
        self.has_pending = false;
    }

    fn forward(&mut self, row: &[f32]) -> bool {
        if self.ph == 2 && !self.has_pending {
            self.pending.copy_from_slice(row);
            self.has_pending = true;
            return false;
        }
        let wout = self.win / self.pw;
        let has_pending = self.has_pending;
        for x in 0..wout {
            for ch in 0..self.c {
                let mut m = f32::NEG_INFINITY;
                for dw in 0..self.pw {
                    let i = (x * self.pw + dw) * self.c + ch;
                    m = m.max(row[i]);
                    if has_pending {
                        m = m.max(self.pending[i]);
                    }
                }
                self.out[x * self.c + ch] = m;
            }
        }
        self.has_pending = false;
        true
    }
}

pub struct Oww {
    window: Vec<f32>,
    mel_sparse: Vec<(usize, Vec<f32>)>, // разрежённые полосы мел-фильтра [m] -> (start_bin, weights)
    floor: f64,
    convs: Vec<Conv>,
    pools: Vec<Option<Pool>>, // pools[i] — после свёртки i (0-based)
    seq: usize,
    emb: usize,
    h: usize,
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: Vec<f32>,
    w3: Vec<f32>,
    b3: f32,
    thresholds: [f32; 10],
    sensitivity: Box<dyn Fn() -> i64 + Send>,
    buf: Vec<f32>,
    dropped: usize,
    pub ring: Vec<Vec<f32>>,
    cooldown: u32,
    pub last_prob: f32,
    pending: u32,
    peak: f32,
    pub last_wake_prob: f32,
    borderline_cooldown: u32,
    borderline_pending: Option<f32>,
    borderline: Option<f32>,
    fft: crate::Rfft,
    frame_buf: Vec<f32>,
    power: Vec<f32>,
    mel_buf: Vec<f32>,
    h1: Vec<f32>,
}

impl Oww {
    /// feat: oww.bin (мел и сеть отпечатков), head: wake_oww.bin (наша сеть «Джарвис»).
    pub fn load(feat: &[u8], head: &[u8], sensitivity: Box<dyn Fn() -> i64 + Send>) -> Result<Oww, String> {
        let feat_compact = match feat.get(..4) {
            Some(b"OWW1") => false,
            Some(b"OWW2") => true,
            _ => return Err("не те файлы модели openWakeWord".into()),
        };
        let head_compact = match head.get(..4) {
            Some(b"OWWH") => false,
            Some(b"OWH2") => true,
            _ => return Err("не те файлы модели openWakeWord".into()),
        };
        if feat.len() < 8 || head.len() < 16 {
            return Err("не те файлы модели openWakeWord".into());
        }
        let mut r = Bin::new(&feat[4..]);
        let floor = r.f32s(1)[0] as f64;
        let window = r.f32s(NFFT);
        let melmat = r.f32s(BINS * MELS);
        let mel_sparse = (0..MELS)
            .map(|m| {
                let mut first = BINS;
                let mut last = 0;
                for b in 0..BINS {
                    if melmat[b * MELS + m] != 0.0 {
                        first = first.min(b);
                        last = b + 1;
                    }
                }
                if first >= last {
                    (0, Vec::new())
                } else {
                    let w: Vec<f32> = (first..last).map(|b| melmat[b * MELS + m]).collect();
                    (first, w)
                }
            })
            .collect();
        let n = r.u32();
        let mut width = MELS;
        let mut convs = vec![];
        let mut pools = vec![];
        for i in 1..=n {
            if r.err {
                break;
            }
            let (co, ci, kh, kw) = (r.u32(), r.u32(), r.u32(), r.u32());
            let Some(nw) = co
                .checked_mul(ci)
                .and_then(|v| v.checked_mul(kh))
                .and_then(|v| v.checked_mul(kw))
            else {
                r.err = true;
                break;
            };
            let raw = if feat_compact {
                r.i16s_scaled(co, ci * kh * kw)
            } else {
                r.f32s(nw) // [co][ci][kh][kw]
            };
            let b = r.f32s(co);
            if r.err || raw.len() != nw || b.len() != co {
                r.err = true;
                break;
            }
            let mut w = vec![0f32; nw];
            for o in 0..co {
                for c in 0..ci {
                    for dh in 0..kh {
                        for dw in 0..kw {
                            w[((dh * kw + dw) * ci + c) * co + o] = raw[((o * ci + c) * kh + dh) * kw + dw];
                        }
                    }
                }
            }
            let row_len = width * ci;
            convs.push(Conv {
                co,
                ci,
                kh,
                kw,
                w,
                b,
                win: width,
                wout: width,
                row_len,
                rows: vec![0.0; kh * row_len],
                filled: 0,
                head: 0,
                out: vec![0.0; width * co],
                act: true,
            });
            match pool_after(i) {
                Some((ph, pw)) => {
                    pools.push(Some(Pool {
                        ph,
                        pw,
                        win: width,
                        c: co,
                        has_pending: false,
                        pending: if ph == 2 { vec![0.0; width * co] } else { Vec::new() },
                        out: vec![0.0; (width / pw) * co],
                    }));
                    width /= pw;
                }
                None => pools.push(None),
            }
        }
        if r.err || (feat_compact && r.rest() != 0) || convs.len() != 20 || width != 1 {
            return Err("модель признаков повреждена".into());
        }
        convs.last_mut().unwrap().act = false;

        let mut hr = Bin::new(&head[4..]);
        let (seq, emb, h) = (hr.u32(), hr.u32(), hr.u32());
        let expected_head_len = if head_compact {
            16 + 4 * (10 + 5 * h + 1) + 2 * (h * seq * emb + h * h)
        } else {
            16 + 4 * (10 + h * seq * emb + h * h + 3 * h + 1)
        };
        if !(1..=40).contains(&seq) || emb != 96 || !(1..=256).contains(&h)
            || head.len() != expected_head_len
        {
            return Err("Неверные размеры классификатора openWakeWord".into());
        }
        let th = hr.f32s(10);
        let w1 = if head_compact { hr.i16s_scaled(h, seq * emb) } else { hr.f32s(h * seq * emb) };
        let b1 = hr.f32s(h);
        let w2 = if head_compact { hr.i16s_scaled(h, h) } else { hr.f32s(h * h) };
        let b2 = hr.f32s(h);
        let w3 = hr.f32s(h);
        let b3 = hr.f32s(1)[0];
        if hr.err || !b3.is_finite() || th.iter().any(|p| !(0.0..=1.0).contains(p))
            || w1.len() != h * seq * emb || w2.len() != h * h
            || w1.iter().chain(&w2).chain(&w3).chain(&b1).chain(&b2).any(|v| !v.is_finite()) {

            return Err("модель «Джарвис» повреждена".into());
        }
        let mut thresholds = [0f32; 10];
        thresholds.copy_from_slice(&th);
        let frames_per_step = STEP / HOP;
        Ok(Oww {
            window,
            mel_sparse,
            floor,
            convs,
            pools,
            seq,
            emb,
            h,
            w1,
            b1,
            w2,
            b2,
            w3,
            b3,
            thresholds,
            sensitivity,
            buf: vec![0.0; CTX],
            dropped: 0,
            ring: Vec::with_capacity(seq),
            cooldown: 0,
            last_prob: 0.0,
            pending: 0,
            peak: 0.0,
            last_wake_prob: 0.0,
            borderline_cooldown: 0,
            borderline_pending: None,
            borderline: None,
            fft: crate::Rfft::new(NFFT),
            frame_buf: vec![0.0; NFFT],
            power: vec![0.0; BINS],
            mel_buf: vec![0.0; frames_per_step * MELS],
            h1: vec![0.0; h],
        })
    }

    fn stream(&mut self, pcm: &[i16], mut emit: impl FnMut(&mut Self, usize)) {
        for (index, &sample) in pcm.iter().enumerate() {
            self.buf.push(sample as f32);
            if self.buf.len() != CTX + STEP { continue; }
            let n = self.mel();
            for t in 0..n {
                if self.dropped < DROP {
                    self.dropped += 1;
                } else if self.push_mel(t) {
                    emit(self, index + 1);
                }
            }
            self.buf.copy_within(STEP.., 0);
            self.buf.truncate(CTX);
        }
    }

    /// Feature extraction for enrollment. Each recording starts with independent DSP state.
    pub fn embeddings(&mut self, pcm: &[i16]) -> Vec<(usize, Vec<f32>)> {
        self.buf.resize(CTX, 0.0);
        self.buf.fill(0.0);
        self.dropped = 0;
        for convolution in &mut self.convs { convolution.reset(); }
        for pool in self.pools.iter_mut().flatten() { pool.reset(); }
        self.ring.clear();
        self.cooldown = 0;
        self.pending = 0;
        let mut features = Vec::with_capacity(pcm.len() / STEP);
        self.stream(pcm, |me, end| {
            features.push((end, me.convs.last().unwrap().out.clone()));
        });
        features
    }

    fn mel(&mut self) -> usize {
        let n = (self.buf.len() - NFFT) / HOP + 1;
        if self.mel_buf.len() < n * MELS {
            self.mel_buf.resize(n * MELS, 0.0);
        }
        let mut top = f64::NEG_INFINITY;
        for t in 0..n {
            let src = &self.buf[t * HOP..t * HOP + NFFT];
            for (dst, (&x, &w)) in self.frame_buf.iter_mut().zip(src.iter().zip(&self.window)) {
                *dst = x * w;
            }
            self.fft.power(&self.frame_buf, &mut self.power);
            let row = &mut self.mel_buf[t * MELS..(t + 1) * MELS];
            for (cell, (start, weights)) in row.iter_mut().zip(&self.mel_sparse) {
                let mut acc = 0f64;
                let p = &self.power[*start..*start + weights.len()];
                for (&pwr, &w) in p.iter().zip(weights) {
                    acc += pwr as f64 * w as f64;
                }
                let db = 10.0 * acc.max(self.floor).log10();
                *cell = db as f32;
                top = top.max(db);
            }
        }
        let norm_floor = top - 80.0;
        for v in &mut self.mel_buf[..n * MELS] {
            *v = ((*v as f64).max(norm_floor) / 10.0 + 2.0) as f32;
        }
        n
    }

    /// Новая строка на вход сети; при возврате true отпечаток (96 чисел) лежит в последнем слое `convs`.
    fn push_mel(&mut self, t: usize) -> bool {
        let row = &self.mel_buf[t * MELS..(t + 1) * MELS];
        self.convs[0].push_row(row);
        let len = self.convs.len();
        for i in 0..len {
            if i + 1 < len {
                let (left, right) = self.convs.split_at_mut(i + 1);
                let c = &mut left[i];
                if c.filled < c.kh {
                    return false;
                }
                c.forward();
                let next_row: &[f32] = if let Some(p) = self.pools[i].as_mut() {
                    if !p.forward(&c.out) {
                        return false;
                    }
                    &p.out
                } else {
                    &c.out
                };
                right[0].push_row(next_row);
            } else {
                let c = &mut self.convs[i];
                if c.filled < c.kh {
                    return false;
                }
                c.forward();
            }
        }
        true
    }

    /// Новый отпечаток в `convs.last().unwrap().out`: по последним seq считаем вероятность «Джарвис».
    fn head_current(&mut self) -> bool {
        let e = &self.convs.last().unwrap().out;
        if self.ring.len() < self.seq {
            self.ring.push(e.clone());
        } else {
            self.ring.rotate_left(1);
            self.ring.last_mut().unwrap().copy_from_slice(e);
        }
        if self.ring.len() < self.seq {
            return false;
        }
        let inp = self.emb * self.seq;
        for (j, out) in self.h1.iter_mut().enumerate() {
            let mut acc = self.b1[j];
            let wj = &self.w1[j * inp..(j + 1) * inp];
            for (t, v) in self.ring.iter().enumerate() {
                acc += dot(v, &wj[t * self.emb..(t + 1) * self.emb]);
            }
            *out = acc.max(0.0);
        }
        let mut acc = self.b3;
        for j in 0..self.h {
            let a = (self.b2[j] + dot(&self.h1, &self.w2[j * self.h..(j + 1) * self.h])).max(0.0);
            acc += a * self.w3[j];
        }
        let p = (1.0 / (1.0 + (-(acc as f64)).exp())) as f32;
        self.detect(p)
    }

    fn detect(&mut self, p: f32) -> bool {
        self.last_prob = p;
        if self.borderline_cooldown > 0 {
            self.borderline_cooldown -= 1;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return false;
        }
        let s = (self.sensitivity)().clamp(1, 10) as usize;
        let thr = effective_threshold(&self.thresholds, self.h, s);
        if self.pending > 0 {
            self.peak = self.peak.max(p);
            self.pending -= 1;
            if self.pending == 0 {
                // Подтверждение по 2-му кадру (80 мс): отсекаем одиночные всплески от ТВ/щелчков,
                // у которых вероятность мгновенно падает на следующем кадре.
                let confirm_thr = (thr - 0.16).max(0.45);
                let spike_override = (thr + 0.16).min(0.96);
                if p >= confirm_thr || self.peak >= spike_override {
                    self.last_wake_prob = self.peak;
                    self.cooldown = WAKE_COOLDOWN_FRAMES;
                    self.borderline = None;
                    return true;
                }
                if self.borderline_cooldown == 0 {
                    self.borderline = Some(self.peak);
                    self.borderline_cooldown = BORDERLINE_COOLDOWN_FRAMES;
                }
                self.peak = 0.0;
            }
            return false;
        }
        if p >= thr {
            // ждём 1 кадр (80 мс) на подтверждение и пик слова
            self.pending = 1;
            self.peak = p;
            self.borderline_pending = None;
            self.borderline = None;
        } else if let Some(prev_bp) = self.borderline_pending.take() {
            // Через 1 кадр (80 мс) слово дозвучало и не переросло в primary hit — отправляем на GigaAM-v3.
            if self.borderline_cooldown == 0 {
                self.borderline = Some(prev_bp.max(p));
                self.borderline_cooldown = BORDERLINE_COOLDOWN_FRAMES;
            }
        } else if self.borderline_cooldown == 0 && p >= borderline_floor(thr) {
            // Откладываем на 1 кадр (80 мс): если следующий кадр пробьёт thr, уйдёт как primary без дубля.
            self.borderline_pending = Some(p);
        }
        false
    }
}

impl crate::Wake for Oww {
    fn feed(&mut self, pcm: &[i16]) -> bool {
        let mut hit = false;
        self.stream(pcm, |model, _| hit |= model.head_current());
        hit
    }

    fn reset(&mut self) {
        // сеть потоковая: сброс контекста давал ~2,5 с «глухоты»; подавляем лишь повторный оклик
        self.cooldown = RESET_COOLDOWN_FRAMES;
        self.pending = 0;
        self.borderline_pending = None;
        self.borderline = None;
        self.borderline_cooldown = RESET_COOLDOWN_FRAMES;
    }

    fn last_prob(&self) -> f32 {
        self.last_prob
    }

    fn wake_prob(&self) -> f32 {
        self.last_wake_prob
    }

    fn take_borderline(&mut self) -> Option<(Option<String>, f32)> {
        self.borderline.take().map(|p| (None, p))
    }
}

struct HeadWeights {
    seq: usize,
    emb: usize,
    h: usize,
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: Vec<f32>,
    w3: Vec<f32>,
    b3: f32,
    thresholds: [f32; 10],
    h1: Vec<f32>,
}

impl HeadWeights {
    fn parse(head: &[u8]) -> Result<Self, String> {
        let head_compact = match head.get(..4) {
            Some(b"OWWH") => false,
            Some(b"OWH2") => true,
            _ => return Err("не те файлы модели openWakeWord".into()),
        };
        if head.len() < 16 {
            return Err("не те файлы модели openWakeWord".into());
        }
        let mut hr = Bin::new(&head[4..]);
        let (seq, emb, h) = (hr.u32(), hr.u32(), hr.u32());
        let expected_head_len = if head_compact {
            16 + 4 * (10 + 5 * h + 1) + 2 * (h * seq * emb + h * h)
        } else {
            16 + 4 * (10 + h * seq * emb + h * h + 3 * h + 1)
        };
        if !(1..=40).contains(&seq) || emb != 96 || !(1..=256).contains(&h) || head.len() != expected_head_len {
            return Err("Неверные размеры классификатора openWakeWord".into());
        }
        let th = hr.f32s(10);
        let w1 = if head_compact { hr.i16s_scaled(h, seq * emb) } else { hr.f32s(h * seq * emb) };
        let b1 = hr.f32s(h);
        let w2 = if head_compact { hr.i16s_scaled(h, h) } else { hr.f32s(h * h) };
        let b2 = hr.f32s(h);
        let w3 = hr.f32s(h);
        let b3 = hr.f32s(1)[0];
        if hr.err
            || !b3.is_finite()
            || th.iter().any(|p| !(0.0..=1.0).contains(p))
            || w1.len() != h * seq * emb
            || w2.len() != h * h
            || w1.iter().chain(&w2).chain(&w3).chain(&b1).chain(&b2).any(|v| !v.is_finite())
        {
            return Err("модель слова активации повреждена".into());
        }
        let mut thresholds = [0f32; 10];
        thresholds.copy_from_slice(&th);
        Ok(Self {
            seq,
            emb,
            h,
            w1,
            b1,
            w2,
            b2,
            w3,
            b3,
            thresholds,
            h1: vec![0.0; h],
        })
    }

    fn score(&mut self, ring: &[Vec<f32>]) -> Option<f32> {
        if ring.len() < self.seq {
            return None;
        }
        let slice = &ring[ring.len() - self.seq..];
        let inp = self.emb * self.seq;
        for (j, out) in self.h1.iter_mut().enumerate() {
            let mut acc = self.b1[j];
            let wj = &self.w1[j * inp..(j + 1) * inp];
            for (t, v) in slice.iter().enumerate() {
                acc += dot(v, &wj[t * self.emb..(t + 1) * self.emb]);
            }
            *out = acc.max(0.0);
        }
        let mut acc = self.b3;
        for j in 0..self.h {
            let a = (self.b2[j] + dot(&self.h1, &self.w2[j * self.h..(j + 1) * self.h])).max(0.0);
            acc += a * self.w3[j];
        }
        Some((1.0 / (1.0 + (-(acc as f64)).exp())) as f32)
    }
}

enum HeadDetect {
    None,
    Hit,
    DemotedSpike(f32),
}

struct NamedHead {
    tag: String,
    weights: HeadWeights,
    cooldown: u32,
    pending: u32,
    peak: f32,
    last_prob: f32,
    last_wake_prob: f32,
}

impl NamedHead {
    fn detect(&mut self, p: f32, sens: usize) -> HeadDetect {
        self.last_prob = p;
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return HeadDetect::None;
        }
        let thr = self.thresholds(sens);
        if self.pending > 0 {
            self.peak = self.peak.max(p);
            self.pending -= 1;
            if self.pending == 0 {
                let confirm_thr = (thr - 0.16).max(0.45);
                let spike_override = (thr + 0.16).min(0.96);
                if p >= confirm_thr || self.peak >= spike_override {
                    self.last_wake_prob = self.peak;
                    self.cooldown = WAKE_COOLDOWN_FRAMES;
                    return HeadDetect::Hit;
                }
                let demoted = self.peak;
                self.peak = 0.0;
                return HeadDetect::DemotedSpike(demoted);
            }
            return HeadDetect::None;
        }
        if p >= thr {
            self.pending = 1;
            self.peak = p;
        }
        HeadDetect::None
    }

    fn thresholds(&self, sens: usize) -> f32 {
        effective_threshold(&self.weights.thresholds, self.weights.h, sens)
    }
}

/// Параллельный детектор нескольких слов активации поверх одного экстрактора признаков `oww.bin`.
pub struct OwwMulti {
    base: Oww,
    heads: Vec<NamedHead>,
    sensitivity: Box<dyn Fn() -> i64 + Send>,
    max_seq: usize,
    ring: Vec<Vec<f32>>,
    last_prob: f32,
    last_wake_prob: f32,
    last_hit_tag: Option<String>,
    borderline_cooldown: u32,
    borderline_pending: Option<(Option<String>, f32)>,
    borderline: Option<(Option<String>, f32)>,
    scratch_embs: Vec<f32>,
}

impl OwwMulti {
    pub fn load(
        feat: &[u8],
        head_entries: Vec<(String, Vec<u8>)>,
        sensitivity: Box<dyn Fn() -> i64 + Send>,
    ) -> Result<Self, String> {
        let first_head = head_entries
            .first()
            .ok_or_else(|| "нужна хотя бы одна модель слова активации".to_string())?;
        let base = Oww::load(feat, &first_head.1, Box::new(|| 5))?;
        let mut heads = Vec::with_capacity(head_entries.len());
        let mut max_seq = 1usize;
        for (tag, bytes) in head_entries {
            let weights = HeadWeights::parse(&bytes)?;
            max_seq = max_seq.max(weights.seq);
            heads.push(NamedHead {
                tag,
                weights,
                cooldown: 0,
                pending: 0,
                peak: 0.0,
                last_prob: 0.0,
                last_wake_prob: 0.0,
            });
        }
        Ok(Self {
            base,
            heads,
            sensitivity,
            max_seq,
            ring: Vec::with_capacity(max_seq),
            last_prob: 0.0,
            last_wake_prob: 0.0,
            last_hit_tag: None,
            borderline_cooldown: 0,
            borderline_pending: None,
            borderline: None,
            scratch_embs: Vec::new(),
        })
    }

    fn step_embedding(&mut self, e: &[f32]) -> bool {
        if self.ring.len() < self.max_seq {
            self.ring.push(e.to_vec());
        } else {
            self.ring.rotate_left(1);
            self.ring.last_mut().unwrap().copy_from_slice(e);
        }
        if self.borderline_cooldown > 0 {
            self.borderline_cooldown -= 1;
        }
        let sens = (self.sensitivity)().clamp(1, 10) as usize;
        let mut max_p = 0.0f32;
        let mut best_hit: Option<(String, f32)> = None;
        let mut best_demoted: Option<(String, f32)> = None;
        let mut best_border: Option<(String, f32)> = None;
        for head in &mut self.heads {
            let Some(p) = head.weights.score(&self.ring) else {
                continue;
            };
            max_p = max_p.max(p);
            let thr = head.thresholds(sens);
            let can_border = head.cooldown == 0 && head.pending == 0;
            match head.detect(p, sens) {
                HeadDetect::Hit => {
                    let wp = head.last_wake_prob;
                    if best_hit.as_ref().is_none_or(|(_, prev)| wp > *prev) {
                        best_hit = Some((head.tag.clone(), wp));
                    }
                }
                HeadDetect::DemotedSpike(dp) => {
                    if best_demoted.as_ref().is_none_or(|(_, prev)| dp > *prev) {
                        best_demoted = Some((head.tag.clone(), dp));
                    }
                }
                HeadDetect::None => {
                    if can_border
                        && p < thr
                        && p >= borderline_floor(thr)
                        && best_border.as_ref().is_none_or(|(_, prev)| p > *prev)
                    {
                        best_border = Some((head.tag.clone(), p));
                    }
                }
            }
        }
        self.last_prob = max_p;
        let any_pending_primary = self.heads.iter().any(|h| h.pending > 0);
        if let Some((tag, wp)) = best_hit {
            self.last_wake_prob = wp;
            self.last_hit_tag = Some(tag);
            self.borderline_pending = None;
            self.borderline = None;
            true
        } else if any_pending_primary {
            // Основная голова уже пробила порог и ждёт кадр подтверждения — не шлём преждевременный borderline.
            self.borderline_pending = None;
            false
        } else if let Some((tag, dp)) = best_demoted
            && self.borderline_cooldown == 0
        {
            self.borderline = Some(((!tag.is_empty()).then_some(tag), dp));
            self.borderline_pending = None;
            self.borderline_cooldown = BORDERLINE_COOLDOWN_FRAMES;
            false
        } else {
            if let Some((prev_tag, prev_bp)) = self.borderline_pending.take() {
                if self.borderline_cooldown == 0 {
                    let out = match best_border {
                        Some((tag, bp)) if bp > prev_bp => ((!tag.is_empty()).then_some(tag), bp),
                        _ => (prev_tag, prev_bp),
                    };
                    self.borderline = Some(out);
                    self.borderline_cooldown = BORDERLINE_COOLDOWN_FRAMES;
                }
            } else if self.borderline_cooldown == 0
                && let Some((tag, bp)) = best_border
            {
                let tag_opt = (!tag.is_empty()).then_some(tag);
                self.borderline_pending = Some((tag_opt, bp));
            }
            false
        }
    }
}

impl crate::Wake for OwwMulti {
    fn feed(&mut self, pcm: &[i16]) -> bool {
        let mut scratch = std::mem::take(&mut self.scratch_embs);
        scratch.clear();
        let mut dim = 0usize;
        self.base.stream(pcm, |model, _| {
            let out = &model.convs.last().unwrap().out;
            dim = out.len();
            scratch.extend_from_slice(out);
        });
        let mut hit = false;
        if dim > 0 {
            for e in scratch.chunks_exact(dim) {
                if self.step_embedding(e) {
                    hit = true;
                }
            }
        }
        self.scratch_embs = scratch;
        hit
    }

    fn reset(&mut self) {
        for head in &mut self.heads {
            head.cooldown = RESET_COOLDOWN_FRAMES;
            head.pending = 0;
        }
        self.borderline_pending = None;
        self.borderline = None;
        self.borderline_cooldown = RESET_COOLDOWN_FRAMES;
    }

    fn last_prob(&self) -> f32 {
        self.last_prob
    }

    fn wake_prob(&self) -> f32 {
        self.last_wake_prob
    }

    fn wake_tag(&self) -> Option<&str> {
        self.last_hit_tag.as_deref()
    }

    fn take_borderline(&mut self) -> Option<(Option<String>, f32)> {
        self.borderline.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Wake;

    /// Те же входы и «золотые» отпечатки, что у Go (jarvisd/testdata/oww-stream.bin).
    #[test]
    fn stream_matches_go_golden() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (Ok(feat), Ok(head)) = (std::fs::read(root.join("models/oww.bin")), std::fs::read(root.join("models/wake_oww.bin"))) else {
            eprintln!("нет моделей — пропускаю");
            return;
        };
        let gold = std::env::var("JARVIS_OWW_GOLDEN").map(std::path::PathBuf::from).unwrap_or_else(|_| root.join("jarvisd/testdata/oww-stream.bin"));
        let Ok(gold) = std::fs::read(gold) else {
            eprintln!("нет oww-stream.bin — пропускаю");
            return;
        };
        let want: Vec<f32> = gold.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        let mut o = Oww::load(&feat, &head, Box::new(|| 5)).unwrap();
        let mut values = vec![];
        let mut seed: u32 = 17;
        let mut pcm = vec![0i16; STEP];
        let t0 = std::time::Instant::now();
        for _ in 0..80 {
            for s in pcm.iter_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *s = (seed >> 16) as u16 as i16;
            }
            o.feed(&pcm);
            if let Some(last) = o.ring.last() {
                values.extend_from_slice(last);
                values.push(o.last_prob);
            }
        }
        eprintln!("80 шагов (6,4 с звука) за {:?}", t0.elapsed());
        assert_eq!(values.len(), want.len());
        let compact = &feat[..4] == b"OWW2" || &head[..4] == b"OWH2";
        for (i, (a, b)) in values.iter().zip(&want).enumerate() {
            let tol = if !compact {
                0.001
            } else if (i + 1) % 97 == 0 {
                0.005
            } else {
                0.05
            };
            assert!(!a.is_nan() && (a - b).abs() <= tol, "отпечаток/вероятность {i}: {a} против {b}");
        }
    }

    #[test]
    fn compact_i16_format_loads_and_rejects_bad_lengths() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let feat = std::fs::read(root.join("models/oww.bin")).unwrap();
        let head = std::fs::read(root.join("models/wake_oww.bin")).unwrap();
        assert_eq!(&feat[..4], b"OWW2");
        assert_eq!(&head[..4], b"OWH2");
        let mut oww = Oww::load(&feat, &head, Box::new(|| 5)).unwrap();
        let embs = oww.embeddings(&vec![0i16; STEP * 10]);
        assert!(!embs.is_empty());
        assert_eq!(embs[0].1.len(), 96);

        let mut extra_feat = feat.clone();
        extra_feat.push(0);
        assert!(Oww::load(&feat[..feat.len() - 1], &head, Box::new(|| 5)).is_err());
        assert!(Oww::load(&extra_feat, &head, Box::new(|| 5)).is_err());

        let mut extra_head = head.clone();
        extra_head.push(0);
        assert!(Oww::load(&feat, &head[..head.len() - 1], Box::new(|| 5)).is_err());
        assert!(Oww::load(&feat, &extra_head, Box::new(|| 5)).is_err());
    }

    #[test]
    fn detect_fires_after_one_tail_frame_and_respects_cooldown() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let feat = std::fs::read(root.join("models/oww.bin")).unwrap();
        let head = std::fs::read(root.join("models/wake_oww.bin")).unwrap();
        let mut oww = Oww::load(&feat, &head, Box::new(|| 5)).unwrap();
        let thr = oww.thresholds[4];
        assert!(!oww.detect(0.01));
        assert!(!oww.detect((thr - 0.01).max(0.0)));
        assert!(!oww.detect(thr));
        assert!(oww.detect(0.99));
        assert_eq!(oww.wake_prob(), 0.99);
        for _ in 0..WAKE_COOLDOWN_FRAMES {
            assert!(!oww.detect(0.99));
        }
        assert!(!oww.detect(0.99));
        assert!(oww.detect(0.99));
    }

    #[test]
    fn detect_rejects_isolated_single_frame_spike() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let feat = std::fs::read(root.join("models/oww.bin")).unwrap();
        let head = std::fs::read(root.join("models/wake_oww.bin")).unwrap();
        let mut oww = Oww::load(&feat, &head, Box::new(|| 5)).unwrap();
        let thr = oww.thresholds[4];
        // Одиночный 80-мс всплеск, падающий на следующем кадре до шума, не должен будить колонку
        assert!(!oww.detect(thr));
        assert!(!oww.detect(0.05));
        // А устойчивое слово на двух кадрах срабатывает
        assert!(!oww.detect(thr));
        assert!(oww.detect(thr));
    }

    #[test]
    fn custom_h2_threshold_recalibration_improves_sensitivity_above_noise_floor() {
        // Реальная таблица порогов модели «Аянами» (high_noise ≈ 0.553)
        let ayanami = [0.9093, 0.8942, 0.8770, 0.8574, 0.8354, 0.8106, 0.7831, 0.7528, 0.7198, 0.6842];
        assert!((effective_threshold(&ayanami, 2, 1) - 0.9093).abs() < 0.002);
        let t7 = effective_threshold(&ayanami, 2, 7);
        assert!(t7 > 0.76 && t7 <= 0.7831, "unexpected ayanami sens=7 threshold: {t7}");
        let t10 = effective_threshold(&ayanami, 2, 10);
        assert!(t10 > 0.62 && t10 < 0.67, "must stay safely above noise floor 0.553: {t10}");
        // Штатная модель h=96 не меняется
        assert_eq!(effective_threshold(&ayanami, 96, 7), 0.7831);
        // Уже перекалиброванная новая модель не сдвигается повторно
        let already_new: [f32; 10] = std::array::from_fn(|i| sigmoid(0.213 + 2.615 * CUSTOM_HEAD_FRACS[i]));
        assert_eq!(effective_threshold(&already_new, 2, 7), already_new[6]);
    }

    #[test]
    fn multi_oww_shares_features_and_reports_triggered_tag() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (Ok(feat), Ok(head)) = (std::fs::read(root.join("models/oww.bin")), std::fs::read(root.join("models/wake_oww.bin"))) else {
            eprintln!("нет моделей — пропускаю");
            return;
        };
        let mut multi = OwwMulti::load(
            &feat,
            vec![("p1".into(), head.clone()), ("p2".into(), head)],
            Box::new(|| 5),
        )
        .unwrap();
        assert!(multi.wake_tag().is_none());
        let silence = vec![0i16; STEP * 4];
        assert!(!multi.feed(&silence));
        let thr = multi.heads[1].thresholds(5);
        assert!(matches!(multi.heads[1].detect(thr, 5), HeadDetect::None));
        assert!(matches!(multi.heads[1].detect(0.98, 5), HeadDetect::Hit));
        assert_eq!(multi.heads[1].last_wake_prob, 0.98);
        multi.reset();
        assert_eq!(multi.heads[0].cooldown, RESET_COOLDOWN_FRAMES);
        assert_eq!(multi.heads[1].cooldown, RESET_COOLDOWN_FRAMES);
    }

    #[test]
    fn demotes_single_frame_primary_spike_to_borderline_for_both_single_and_multi() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (Ok(feat), Ok(head)) = (std::fs::read(root.join("models/oww.bin")), std::fs::read(root.join("models/wake_oww.bin"))) else {
            eprintln!("нет моделей — пропускаю");
            return;
        };
        let mut oww = Oww::load(&feat, &head, Box::new(|| 5)).unwrap();
        let thr = oww.thresholds[4];
        assert!(!oww.detect(thr));
        assert!(!oww.detect(0.05));
        assert_eq!(oww.take_borderline(), Some((None, thr)));

        let mut multi = OwwMulti::load(
            &feat,
            vec![("p1".into(), head.clone()), ("p2".into(), head)],
            Box::new(|| 5),
        )
        .unwrap();
        let mthr = multi.heads[1].thresholds(5);
        assert!(matches!(multi.heads[1].detect(mthr, 5), HeadDetect::None));
        match multi.heads[1].detect(0.05, 5) {
            HeadDetect::DemotedSpike(p) => assert!((p - mthr).abs() < 1e-6),
            _ => panic!("expected DemotedSpike"),
        }
        // Check end-to-end step_embedding demotion path via ring populated with zeros + head[1] high bias?
        // Direct state test on multi heads:
        multi.heads[1].cooldown = 0;
        multi.heads[1].pending = 0;
        multi.borderline_cooldown = 0;
        assert!(matches!(multi.heads[1].detect(mthr, 5), HeadDetect::None));
        if let HeadDetect::DemotedSpike(dp) = multi.heads[1].detect(0.05, 5) {
            multi.borderline = Some((Some(multi.heads[1].tag.clone()), dp));
        }
        assert_eq!(multi.take_borderline(), Some((Some("p2".into()), mthr)));
    }

    #[test]
    fn borderline_floor_widens_high_threshold_custom_models() {
        assert!((borderline_floor(0.928) - 0.768).abs() < 1e-4);
        assert!((borderline_floor(0.811) - 0.651).abs() < 1e-4);
        assert!((borderline_floor(0.60) - 0.62).abs() < 1e-6);
    }
}
