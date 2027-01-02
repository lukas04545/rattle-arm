// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! The quoted strings of a printed list.

pub type Result<T> = std::result::Result<T, String>;

pub struct Tokens<'a> {
    rest: std::str::Split<'a, char>,
}

impl<'a> Tokens<'a> {
    pub fn new(text: &'a str) -> Self {
        Tokens { rest: text.split('"') }
    }

    pub fn try_next(&mut self) -> Option<&'a str> {
        self.rest.next()?;
        self.rest.next()
    }

    pub fn next(&mut self) -> Result<&'a str> {
        self.try_next().ok_or_else(|| "the tokens end too soon".to_string())
    }

    pub fn number(&mut self) -> Result<u64> {
        let token = self.next()?;
        token.parse().map_err(|_| format!("{token} is no number"))
    }
}

/// As `Tokens`, over a slice, for a part that is read more than once or not at all.
pub struct Part<'a> {
    pub rest: &'a [&'a str],
}

impl<'a> Part<'a> {
    pub fn peek(&self) -> Result<&'a str> {
        self.rest.first().copied().ok_or_else(|| "a part ends too soon".to_string())
    }

    pub fn next(&mut self) -> Result<&'a str> {
        let first = self.peek()?;
        self.rest = &self.rest[1..];
        Ok(first)
    }

    pub fn number(&mut self) -> Result<u64> {
        let token = self.next()?;
        token.parse().map_err(|_| format!("{token} is no number"))
    }
}
