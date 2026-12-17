//! Pure-Rust VCDIFF / xdelta3 FGK adaptive Huffman secondary compressor (`id = 16`, `xdelta3-fgk.h`).
//!
//! Arena-indexed 1-to-1 port of `xdelta3-fgk.h`: persistent Faller-Gallager-Knuth dynamic
//! Huffman tree with doubly-linked weight blocks, LSB-first byte bitstream, and MSB-first
//! zero-frequency escape symbol indices.

use super::PatchError;

const ALPHABET_SIZE: usize = 256;
const TOTAL_NODES: usize = (2 * ALPHABET_SIZE) - 1;
const TOTAL_BLOCKS: usize = 2 * TOTAL_NODES;
const NONE: usize = usize::MAX;

#[derive(Clone, Copy)]
struct FgkNode {
    weight: u32,
    parent: usize,
    left_child: usize,
    right_child: usize,
    left: usize,
    right: usize,
    my_block: usize,
}

impl Default for FgkNode {
    fn default() -> Self {
        Self {
            weight: 0,
            parent: NONE,
            left_child: NONE,
            right_child: NONE,
            left: NONE,
            right: NONE,
            my_block: NONE,
        }
    }
}

/// Persistent adaptive Huffman decoder state across xdelta3 windows.
pub(crate) struct FgkStream {
    zero_freq_count: usize,
    zero_freq_exp: usize,
    zero_freq_rem: usize,
    coded_depth: usize,
    coded_bits: [u8; ALPHABET_SIZE],
    nodes: Vec<FgkNode>,
    blocks: Vec<usize>,
    free_blocks: Vec<usize>,
    decode_ptr: usize,
    remaining_zeros: usize,
    root_node: usize,
    free_node: usize,
}

impl Default for FgkStream {
    fn default() -> Self {
        Self::new()
    }
}

impl FgkStream {
    pub(crate) fn new() -> Self {
        let mut nodes = vec![FgkNode::default(); TOTAL_NODES];
        for (i, node) in nodes.iter_mut().take(ALPHABET_SIZE).enumerate() {
            node.right_child = if i < ALPHABET_SIZE - 1 { i + 1 } else { NONE };
            node.left_child = if i >= 1 { i - 1 } else { NONE };
        }
        let mut s = Self {
            zero_freq_count: ALPHABET_SIZE + 2,
            zero_freq_exp: 0,
            zero_freq_rem: 0,
            coded_depth: 0,
            coded_bits: [0; ALPHABET_SIZE],
            nodes,
            blocks: vec![NONE; TOTAL_BLOCKS],
            free_blocks: (0..TOTAL_BLOCKS).rev().collect(),
            decode_ptr: 0,
            remaining_zeros: 0,
            root_node: 0,
            free_node: ALPHABET_SIZE,
        };
        // Two calls bring `zero_freq_count` to 256 with `exp = 8, rem = 0`.
        s.factor_remaining();
        s.factor_remaining();
        s
    }

    fn make_block(&mut self, leader: usize) -> Result<usize, PatchError> {
        let idx = self
            .free_blocks
            .pop()
            .ok_or_else(|| PatchError("FGK block pool exhausted".into()))?;
        self.blocks[idx] = leader;
        Ok(idx)
    }

    fn free_block(&mut self, block_idx: usize) {
        if block_idx != NONE {
            self.blocks[block_idx] = NONE;
            self.free_blocks.push(block_idx);
        }
    }

    fn factor_remaining(&mut self) {
        self.zero_freq_count -= 1;
        let mut i = self.zero_freq_count;
        self.zero_freq_exp = 0;
        while i > 1 {
            self.zero_freq_exp += 1;
            i >>= 1;
        }
        self.zero_freq_rem = self.zero_freq_count - (1 << self.zero_freq_exp);
    }

    fn eliminate_zero(&mut self, node: usize) {
        if self.zero_freq_count == 1 {
            return;
        }
        self.factor_remaining();

        let lc = self.nodes[node].left_child;
        let rc = self.nodes[node].right_child;
        if lc == NONE {
            self.remaining_zeros = rc;
            if rc != NONE {
                self.nodes[rc].left_child = NONE;
            }
        } else if rc == NONE {
            self.nodes[lc].right_child = NONE;
        } else {
            self.nodes[rc].left_child = lc;
            self.nodes[lc].right_child = rc;
        }
    }

    fn increase_zero_weight(&mut self, n: usize) -> Result<usize, PatchError> {
        let this_zero = n;
        if self.zero_freq_count == 1 {
            self.nodes[this_zero].right_child = NONE;
            let r = self.nodes[this_zero].right;
            self.nodes[this_zero].my_block = if r != NONE && self.nodes[r].weight == 1 {
                self.nodes[r].my_block
            } else {
                self.make_block(this_zero)?
            };
            self.remaining_zeros = NONE;
            return Ok(this_zero);
        }

        let zero_ptr = self.remaining_zeros;
        let new_internal = self.free_node;
        if new_internal >= TOTAL_NODES {
            return Err(PatchError("FGK internal node pool exhausted".into()));
        }
        self.free_node += 1;

        let zp_parent = self.nodes[zero_ptr].parent;
        let zp_right = self.nodes[zero_ptr].right;
        self.nodes[new_internal].parent = zp_parent;
        self.nodes[new_internal].right = zp_right;
        self.nodes[new_internal].weight = 0;
        self.nodes[new_internal].right_child = this_zero;
        self.nodes[new_internal].left = this_zero;

        if self.remaining_zeros == self.root_node {
            self.root_node = new_internal;
            self.nodes[this_zero].my_block = self.make_block(this_zero)?;
            self.nodes[new_internal].my_block = self.make_block(new_internal)?;
        } else {
            self.nodes[zp_right].left = new_internal;
            if self.nodes[zp_parent].right_child == zero_ptr {
                self.nodes[zp_parent].right_child = new_internal;
            } else {
                self.nodes[zp_parent].left_child = new_internal;
            }
            self.nodes[new_internal].my_block = if self.nodes[zp_right].weight == 1 {
                self.nodes[zp_right].my_block
            } else {
                self.make_block(new_internal)?
            };
            self.nodes[this_zero].my_block = self.nodes[new_internal].my_block;
        }

        self.eliminate_zero(this_zero);

        self.nodes[new_internal].left_child = self.remaining_zeros;

        self.nodes[this_zero].right = new_internal;
        self.nodes[this_zero].left = self.remaining_zeros;
        self.nodes[this_zero].parent = new_internal;
        self.nodes[this_zero].left_child = NONE;
        self.nodes[this_zero].right_child = NONE;

        if self.remaining_zeros != NONE {
            self.nodes[self.remaining_zeros].parent = new_internal;
            self.nodes[self.remaining_zeros].right = this_zero;
        }

        Ok(this_zero)
    }

    fn move_right(&mut self, move_fwd: usize) {
        let blk = self.nodes[move_fwd].my_block;
        let move_back = self.blocks[blk];

        if move_fwd == move_back
            || self.nodes[move_fwd].parent == move_back
            || self.nodes[move_fwd].weight == 0
        {
            return;
        }

        let mb_right = self.nodes[move_back].right;
        self.nodes[mb_right].left = move_fwd;

        let mf_left = self.nodes[move_fwd].left;
        if mf_left != NONE {
            self.nodes[mf_left].right = move_back;
        }

        let tmp_r = self.nodes[move_fwd].right;
        self.nodes[move_fwd].right = mb_right;
        if tmp_r == move_back {
            self.nodes[move_back].right = move_fwd;
        } else {
            self.nodes[tmp_r].left = move_back;
            self.nodes[move_back].right = tmp_r;
        }

        let tmp_l = self.nodes[move_back].left;
        self.nodes[move_back].left = mf_left;
        if tmp_l == move_fwd {
            self.nodes[move_fwd].left = move_back;
        } else {
            self.nodes[tmp_l].right = move_fwd;
            self.nodes[move_fwd].left = tmp_l;
        }

        let mf_p = self.nodes[move_fwd].parent;
        let mb_p = self.nodes[move_back].parent;
        let mf_is_r = self.nodes[mf_p].right_child == move_fwd;
        let mb_is_r = self.nodes[mb_p].right_child == move_back;

        self.nodes[move_fwd].parent = mb_p;
        self.nodes[move_back].parent = mf_p;
        if mf_is_r {
            self.nodes[mf_p].right_child = move_back;
        } else {
            self.nodes[mf_p].left_child = move_back;
        }
        if mb_is_r {
            self.nodes[mb_p].right_child = move_fwd;
        } else {
            self.nodes[mb_p].left_child = move_fwd;
        }

        self.blocks[blk] = move_fwd;
    }

    fn promote(&mut self, node: usize) -> Result<(), PatchError> {
        let my_right = self.nodes[node].right;
        let my_left = self.nodes[node].left;
        let cur_block = self.nodes[node].my_block;

        if self.nodes[node].weight == 0 {
            return Ok(());
        }

        if my_left == self.nodes[node].right_child
            && self.nodes[node].left_child != NONE
            && self.nodes[self.nodes[node].left_child].weight == 0
        {
            if self.nodes[node].weight == self.nodes[my_right].weight.saturating_sub(1)
                && my_right != self.root_node
            {
                self.free_block(cur_block);
                let mr_block = self.nodes[my_right].my_block;
                self.nodes[node].my_block = mr_block;
                self.nodes[my_left].my_block = mr_block;
            }
            return Ok(());
        }

        if my_left == self.remaining_zeros {
            return Ok(());
        }

        if my_left != NONE && self.nodes[my_left].my_block == cur_block {
            self.blocks[cur_block] = my_left;
        } else {
            self.free_block(cur_block);
        }

        if self.nodes[node].weight == self.nodes[my_right].weight.saturating_sub(1)
            && my_right != self.root_node
        {
            self.nodes[node].my_block = self.nodes[my_right].my_block;
        } else {
            self.nodes[node].my_block = self.make_block(node)?;
        }
        Ok(())
    }

    fn update_tree(&mut self, n: usize) -> Result<(), PatchError> {
        let mut incr_node = if self.nodes[n].weight == 0 {
            self.increase_zero_weight(n)?
        } else {
            n
        };

        while incr_node != self.root_node {
            self.move_right(incr_node);
            self.promote(incr_node)?;
            self.nodes[incr_node].weight += 1;
            incr_node = self.nodes[incr_node].parent;
        }
        self.nodes[self.root_node].weight += 1;
        Ok(())
    }

    fn nth_zero(&self, mut n: usize) -> Result<usize, PatchError> {
        let mut ret = self.remaining_zeros;
        if ret == NONE {
            return Err(PatchError("FGK no remaining zero-frequency symbols".into()));
        }
        while n != 0 {
            ret = self.nodes[ret].right_child;
            if ret == NONE {
                return Err(PatchError("FGK zero-frequency index out of bounds".into()));
            }
            n -= 1;
        }
        Ok(ret)
    }

    fn decode_bit(&mut self, b: u8) -> Result<bool, PatchError> {
        if self.nodes[self.decode_ptr].weight == 0 {
            let bits_req = if self.zero_freq_rem == 0 {
                self.zero_freq_exp
            } else {
                self.zero_freq_exp + 1
            };
            if self.coded_depth >= ALPHABET_SIZE {
                return Err(PatchError("FGK coded depth overflow".into()));
            }
            self.coded_bits[self.coded_depth] = b;
            self.coded_depth += 1;
            Ok(self.coded_depth >= bits_req)
        } else {
            self.decode_ptr = if b != 0 {
                self.nodes[self.decode_ptr].right_child
            } else {
                self.nodes[self.decode_ptr].left_child
            };
            if self.decode_ptr == NONE {
                return Err(PatchError("FGK walked off invalid tree branch".into()));
            }
            if self.nodes[self.decode_ptr].left_child == NONE {
                if self.nodes[self.decode_ptr].weight != 0 {
                    Ok(true)
                } else {
                    Ok(self.zero_freq_count == 1)
                }
            } else {
                Ok(false)
            }
        }
    }

    fn finish_symbol(&mut self) -> Result<u8, PatchError> {
        let mut elt = self.decode_ptr;
        if self.nodes[self.decode_ptr].weight == 0 {
            let mut n = 0usize;
            if self.coded_depth > 0 {
                for &bit in &self.coded_bits[..self.coded_depth - 1] {
                    n |= bit as usize;
                    n <<= 1;
                }
                n |= self.coded_bits[self.coded_depth - 1] as usize;
            }
            elt = self.nth_zero(n)?;
        }
        self.coded_depth = 0;
        self.update_tree(elt)?;
        self.decode_ptr = self.root_node;
        Ok(elt as u8)
    }

    pub(crate) fn decode_section(
        &mut self,
        compressed: &[u8],
        uncompressed_size: usize,
    ) -> Result<Vec<u8>, PatchError> {
        if uncompressed_size == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(uncompressed_size);
        for &byte in compressed {
            for shift in 0..8u8 {
                let bit = (byte >> shift) & 1;
                if self.decode_bit(bit)? {
                    let sym = self.finish_symbol()?;
                    out.push(sym);
                    if out.len() == uncompressed_size {
                        return Ok(out);
                    }
                }
            }
        }
        Err(PatchError("FGK unexpected end of compressed input".into()))
    }
}
