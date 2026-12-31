//! The two Lua functions behind a script property, with the object's name as a variable.
//!
//! No game or system calls in here, so it can be tested on its own.

/// Text of limited length. `full` is set when something did not fit.
pub struct Text<const N: usize> {
    data: [u8; N],
    len: usize,
    pub full: bool,
}

impl<const N: usize> Text<N> {
    pub fn new() -> Self {
        Text { data: [0; N], len: 0, full: false }
    }
    pub fn push(&mut self, more: &[u8]) {
        if self.full || more.len() > N - self.len {
            self.full = true;
            return;
        }
        self.data[self.len..self.len + more.len()].copy_from_slice(more);
        self.len += more.len();
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

const KEYWORDS: [&[u8]; 21] = [
    b"and", b"break", b"do", b"else", b"elseif", b"end", b"false", b"for", b"function", b"if", b"in",
    b"local", b"nil", b"not", b"or", b"repeat", b"return", b"then", b"true", b"until", b"while",
];

/// Would Lua read this as one name?
fn is_name(text: &[u8]) -> bool {
    !text.is_empty()
        && text.len() < 80
        && !text[0].is_ascii_digit()
        && text.iter().all(|&c| c == b'_' || c.is_ascii_alphanumeric())
        && !KEYWORDS.contains(&text)
}

pub const MAX_DEPTH: usize = 3;

/// `Guard_12_345.Pos` as separate names, each with a zero byte at the end.
pub struct Path {
    data: [u8; 256],
    ends: [usize; MAX_DEPTH + 1],
    pub depth: usize,
}

impl Path {
    pub fn new() -> Self {
        Path { data: [0; 256], ends: [0; MAX_DEPTH + 1], depth: 0 }
    }
    pub fn split(&mut self, text: &[u8]) -> bool {
        for part in text.split(|&c| c == b'.') {
            if self.depth == MAX_DEPTH || !is_name(part) {
                return false;
            }
            let start = self.ends[self.depth];
            self.data[start..start + part.len()].copy_from_slice(part);
            self.depth += 1;
            self.ends[self.depth] = start + part.len() + 1;
        }
        self.depth > 0
    }
    /// Including the zero byte.
    pub fn part(&self, i: usize) -> &[u8] {
        &self.data[self.ends[i]..self.ends[i + 1]]
    }
}

pub struct Names<'a> {
    pub meta: &'a [u8],
    pub getters: &'a [u8],
    pub setters: &'a [u8],
    pub functions: &'a [u8],
}

/// `@P` is the object by name, `@M` its metatable, `@G`, `@S` and `@F` the tables in it.
/// The object is looked up by name on every use, like in the game's own text.
const CODE: &[u8] = b"local g@A = ...
return function(self, key)
    local parent = @P
    local meta = parent.@M
    local getter = meta.@G[key]
    local funcGetter = meta.@F
    if funcGetter then
        funcGetter = funcGetter[key]
    end
    if getter then
        if type(getter) == \"table\" then
            return getter[key]
        else
            return getter(parent, key)
        end
    elseif funcGetter then
        return function(...)
            return funcGetter(@P, unpack(arg))
        end
    else
        getter = meta.@G[\"defaultGetter\"]
        if getter then
            return getter(parent, key, value)
        else
            return nil
        end
    end
end, function(self, key, value)
    local parent = @P
    local meta = parent.@M
    local setter = meta.@S[key]
    if setter then
        if type(setter) == \"table\" then
            setter[key] = value
        else
            return setter(parent, key, value)
        end
    else
        setter = meta.@S[\"defaultSetter\"]
        if setter then
            return setter(parent, key, value)
        else
            rawset(parent, key, value)
        end
    end
end
";

impl Names<'_> {
    pub fn valid(&self) -> bool {
        is_name(self.meta) && is_name(self.getters) && is_name(self.setters) && is_name(self.functions)
    }

    /// Name of the compiled code in the script's registry, with a zero byte.
    pub fn key<const N: usize>(&self, depth: usize, out: &mut Text<N>) {
        out.push(b"yester handlers ");
        out.push(&[b'0' + depth as u8]);
        for name in [self.meta, self.getters, self.setters, self.functions] {
            out.push(b" ");
            out.push(name);
        }
        out.push(b"\0");
    }

    pub fn code<const N: usize>(&self, depth: usize, out: &mut Text<N>) {
        let mut rest = CODE;
        while let Some(at) = rest.iter().position(|&c| c == b'@') {
            out.push(&rest[..at]);
            match rest[at + 1] {
                b'A' => out.push(&b", a, b, c"[..3 * depth]),
                b'P' => out.push(&b"g[a][b][c]"[..1 + 3 * depth]),
                b'M' => out.push(self.meta),
                b'G' => out.push(self.getters),
                b'S' => out.push(self.setters),
                _ => out.push(self.functions),
            }
            rest = &rest[at + 2..];
        }
        out.push(rest);
    }
}
