pub fn add(a: u32, b: u32) -> u32 {
    a + b
}

pub fn sub(a: u32, b: u32) -> u32 {
    a - b
}

/// Deleting `step` leaves its type to inference, so the classic way that mutant
/// doesn't build. In the schema it builds, `step` is 0 and `strides` never ends.
#[derive(Debug, Default)]
pub struct Stride {
    pub step: usize,
    pub end: usize,
}

pub fn stride(raw: &str, end: usize) -> Stride {
    let step = raw.parse().unwrap();
    Stride {
        step,
        ..Stride {
            end,
            ..Default::default()
        }
    }
}

pub fn strides(stride: &Stride) -> usize {
    (0..)
        .take_while(|i| i * stride.step < stride.end)
        .count()
}

#[cfg(test)]
mod test {
    #[test]
    fn add() {
        assert_eq!(super::add(2, 3), 5);
        assert_eq!(super::strides(&super::stride("2", 10)), 5);
    }
}
