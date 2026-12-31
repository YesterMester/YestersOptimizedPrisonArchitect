use core::arch::x86_64::{
    __m128i, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi8,
    _mm_setzero_si128,
};

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct SectorZone {
    kind: i32,
    access: [u8; 12],
}

pub(crate) fn build_row(
    contacts: &[u8],
    zones: &[SectorZone],
    source: usize,
    kind: usize,
    row: &mut [u8],
) {
    let from = &zones[source];
    let permits = |to: &SectorZone| {
        (from.kind == to.kind && (to.kind != 10 || from.access == to.access))
            || kind == 8
            || matches!(to.kind, 0 | 9)
            || to.kind == kind as i32
            || (to.kind == 10 && to.access[kind] != 0)
    };

    row.fill(0);
    let mut groups = contacts.chunks_exact(16);
    for (group, bytes) in groups.by_ref().enumerate() {
        let offset = group * 16;
        let mut nonzero = unsafe {
            let values = _mm_loadu_si128(bytes.as_ptr().cast::<__m128i>());
            !(_mm_movemask_epi8(_mm_cmpeq_epi8(values, _mm_setzero_si128())) as u16)
        };
        while nonzero != 0 {
            let index = offset + nonzero.trailing_zeros() as usize;
            row[index] = u8::from(permits(&zones[index]));
            nonzero &= nonzero - 1;
        }
    }
    let tail = groups.remainder();
    for (index, &contact) in (contacts.len() - tail.len()..).zip(tail) {
        if contact != 0 {
            row[index] = u8::from(permits(&zones[index]));
        }
    }
    row[source] = 1;
}

pub(crate) fn pack_row(row: &[u8], packed: &mut [u64]) -> bool {
    let mut valid = true;
    for (bytes, word) in row.chunks(64).zip(packed) {
        let mut bits = 0;
        let mut groups = bytes.chunks_exact(16);
        for (index, group) in groups.by_ref().enumerate() {
            unsafe {
                let values = _mm_loadu_si128(group.as_ptr().cast::<__m128i>());
                let is_zero = _mm_cmpeq_epi8(values, _mm_setzero_si128());
                let is_one = _mm_cmpeq_epi8(values, _mm_set1_epi8(1));
                let zero_mask = _mm_movemask_epi8(is_zero) as u16;
                let one_mask = _mm_movemask_epi8(is_one) as u16;
                valid &= (zero_mask | one_mask) == u16::MAX;
                bits |= u64::from(one_mask) << (index * 16);
            }
        }
        let tail = groups.remainder();
        for (index, &value) in tail.iter().enumerate() {
            valid &= value <= 1;
            bits |= u64::from(value == 1) << (bytes.len() - tail.len() + index);
        }
        *word = bits;
    }
    valid
}

const UNASSIGNED: u32 = u32::MAX;

#[repr(C)]
pub(crate) struct SectorVisit {
    // One-based DFS index, or zero before discovery.
    index: u32,
    low: u32,
    component: u32,
    next_edge: u32,
    self_reachable: bool,
}

pub(crate) fn component_reachability(
    graph: &[u64],
    visits: &mut [SectorVisit],
    active: &mut [u32],
    search: &mut [u32],
    propagated: &mut [u32],
    reachability: &mut [u64],
) {
    let sectors = visits.len();
    let words = sectors.div_ceil(64);
    let mut index = 0;
    let mut component = 0;
    let mut active_end = 0;
    propagated.fill(UNASSIGNED);

    // Iterative Tarjan DFS emits components in reverse topological order.
    for start in 0..sectors {
        if visits[start].index != 0 {
            continue;
        }
        search[0] = start as u32;
        let mut depth = 1;
        while depth > 0 {
            let node = search[depth - 1] as usize;
            if visits[node].index == 0 {
                index += 1;
                visits[node] = SectorVisit {
                    index,
                    low: index,
                    component: UNASSIGNED,
                    next_edge: 0,
                    self_reachable: false,
                };
                active[active_end] = node as u32;
                active_end += 1;
            }
            let edges = &graph[node * words..][..words];
            if let Some(target) = next_edge(edges, visits[node].next_edge as usize) {
                visits[node].next_edge = (target + 1) as u32;
                if visits[target].index == 0 {
                    search[depth] = target as u32;
                    depth += 1;
                } else if visits[target].component == UNASSIGNED {
                    visits[node].low = visits[node].low.min(visits[target].index);
                }
                continue;
            }
            depth -= 1;
            if depth > 0 {
                let parent = search[depth - 1] as usize;
                visits[parent].low = visits[parent].low.min(visits[node].low);
            }
            if visits[node].low != visits[node].index {
                continue;
            }

            let members_end = active_end;
            let (done, available) = reachability.split_at_mut(component as usize * words);
            let reachable = &mut available[..words];
            loop {
                active_end -= 1;
                let member = active[active_end] as usize;
                visits[member].component = component;
                reachable[member / 64] |= 1 << (member % 64);
                // Store whether the vertex can reach itself through a nonempty path.
                visits[member].self_reachable = member != node
                    || active_end + 1 < members_end
                    || graph[member * words + member / 64] & (1 << (member % 64)) != 0;
                if member == node {
                    break;
                }
            }
            for &member in &active[active_end..members_end] {
                let edges = &graph[member as usize * words..][..words];
                for (word_index, &word) in edges.iter().enumerate() {
                    let mut bits = word;
                    while bits != 0 {
                        let target = word_index * 64 + bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        let target_component = visits[target].component as usize;
                        if target_component != component as usize
                            && propagated[target_component] != component
                        {
                            propagated[target_component] = component;
                            let next = &done[target_component * words..][..words];
                            for (output, &input) in reachable.iter_mut().zip(next) {
                                *output |= input;
                            }
                        }
                    }
                }
            }
            component += 1;
        }
    }
}

fn next_edge(edges: &[u64], start: usize) -> Option<usize> {
    let index = start / 64;
    let first = *edges.get(index)? & (u64::MAX << (start % 64));
    if first != 0 {
        return Some(index * 64 + first.trailing_zeros() as usize);
    }
    edges[index + 1..].iter().position(|&word| word != 0).map(|offset| {
        let word = index + 1 + offset;
        word * 64 + edges[word].trailing_zeros() as usize
    })
}

const EXPANDED_BYTES: [u64; 256] = {
    let mut table = [0; 256];
    let mut value = 0;
    while value < table.len() {
        let mut bit = 0;
        while bit < 8 {
            table[value] |= (((value >> bit) & 1) as u64) << (bit * 8);
            bit += 1;
        }
        value += 1;
    }
    table
};

pub(crate) fn write_reachable_row(
    visit: &SectorVisit,
    reachability: &[u64],
    source: usize,
    row: &mut [u8],
) {
    let words = row.len().div_ceil(64);
    let start = visit.component as usize * words;
    let reached = &reachability[start..][..words];
    let sectors = row.len();
    let mut chunks = row.chunks_exact_mut(8);
    for (index, bytes) in chunks.by_ref().enumerate() {
        let lookup = (reached[index / 8] >> ((index % 8) * 8)) as u8;
        bytes.copy_from_slice(&EXPANDED_BYTES[lookup as usize].to_le_bytes());
    }
    let tail = chunks.into_remainder();
    if !tail.is_empty() {
        let shift = (sectors - tail.len()) % 64;
        let lookup = (reached[words - 1] >> shift) as u8;
        let bytes = EXPANDED_BYTES[lookup as usize].to_le_bytes();
        tail.copy_from_slice(&bytes[..tail.len()]);
    }
    row[source] = u8::from(visit.self_reachable);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(mut matrix: Vec<u8>, n: usize) -> Vec<u8> {
        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    if matrix[i * n + k] == 1 && matrix[k * n + j] == 1 {
                        matrix[i * n + j] = 1;
                    }
                }
            }
        }
        matrix
    }

    fn closure(matrix: &[u8], n: usize) -> Vec<u8> {
        let words = n.div_ceil(64);
        let mut bit_graph = vec![0; n * words];
        for (input, bits) in matrix.chunks(n).zip(bit_graph.chunks_mut(words)) {
            assert!(pack_row(input, bits));
        }
        let mut output = vec![0; n * n];
        let mut visits: Vec<SectorVisit> = (0..n)
            .map(|_| SectorVisit {
                index: 0,
                low: 0,
                component: 0,
                next_edge: 0,
                self_reachable: false,
            })
            .collect();
        let mut reached = vec![0; n * words];
        component_reachability(
            &bit_graph,
            &mut visits,
            &mut vec![0; n],
            &mut vec![0; n],
            &mut vec![0; n],
            &mut reached,
        );
        for (i, row) in output.chunks_mut(n).enumerate() {
            write_reachable_row(&visits[i], &reached, i, row);
        }
        output
    }

    #[test]
    fn directed_cycles_do_not_make_unrelated_nodes_reflexive() {
        let matrix = vec![0, 1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        assert_eq!(
            closure(&matrix, 4),
            vec![1, 1, 1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1],
        );
    }

    #[test]
    fn matches_reference_across_packing_boundaries() {
        let mut seed = 0x52ac_3e29u32;
        for n in [1, 2, 15, 16, 17, 63, 64, 65, 128, 151] {
            for density in [0, 1, 4, 32, 256] {
                let matrix = (0..n * n)
                    .map(|_| {
                        seed ^= seed << 13;
                        seed ^= seed >> 17;
                        seed ^= seed << 5;
                        u8::from(seed % 256 < density)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(closure(&matrix, n), reference(matrix, n));
            }
        }
    }

    #[test]
    fn detects_non_boolean_bytes_in_vector_and_tail() {
        for index in [0, 15, 16, 63, 64, 66] {
            let mut row = [1; 67];
            row[index] = 2;
            assert!(!pack_row(&row, &mut [0; 2]));
        }
    }

    #[test]
    fn route_zoning_preserves_stock_admission_rules_and_diagonal() {
        let mut zones = [SectorZone { kind: 4, access: [0; 12] }; 19];
        zones[0].kind = 10;
        zones[1].kind = 10;
        zones[2].kind = 10;
        zones[2].access[4] = 1;
        zones[3].kind = 10;
        zones[3].access[1] = 1;
        zones[4].kind = 9;
        zones[5].kind = 0;
        zones[6].kind = 7;
        zones[16].kind = 0;
        zones[18].kind = 3;
        let mut contacts = [2; 19];
        contacts[0] = 0;
        contacts[7] = 0;
        contacts[16] = 0;
        let mut row = [7; 19];
        build_row(&contacts, &zones, 0, 4, &mut row);
        assert_eq!(&row[..9], &[1, 1, 1, 0, 1, 1, 0, 0, 1]);
        assert_eq!(&row[16..], &[0, 1, 0]);
        build_row(&contacts, &zones, 0, 8, &mut row);
        assert_eq!(&row[16..], &[0, 1, 1]);
    }
}
