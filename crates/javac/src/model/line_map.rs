use super::*;

pub(crate) struct LineMap {
    pub(crate) starts: Vec<usize>,
    pub(crate) mapped: Option<Vec<u32>>,
}
impl LineMap {
    #[allow(dead_code)]
    pub(crate) fn new(source: &str) -> Self {
        let mut starts = vec![0usize];
        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(index + 1);
            }
        }
        Self {
            starts,
            mapped: None,
        }
    }

    pub(crate) fn from_mapped(mapped: Vec<u32>) -> Self {
        Self {
            starts: Vec::new(),
            mapped: Some(mapped),
        }
    }

    pub(crate) fn line(&self, offset: usize) -> u32 {
        if let Some(mapped) = &self.mapped {
            return mapped
                .get(offset)
                .copied()
                .or_else(|| mapped.last().copied())
                .unwrap_or(1);
        }
        let index = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        (index + 1) as u32
    }
}
