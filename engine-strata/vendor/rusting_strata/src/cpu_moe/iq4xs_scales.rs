//! The 8 six-bit scales of an IQ4_XS block, one per byte (0 to 63), two ways with the same bytes: with PDEP, or
//! with shifts on AMD's Zen and Zen 2, where PDEP is slow.
//! From RustingStrata pull request 542 (commit 1d41e8a8, after 1.9.0) by Vasyl-Trefilov.
use std::arch::x86_64::*;

/// `sl` has the low 4 bits of every scale, `sh` the high 2.
#[inline(always)]
pub(super) fn unpack(sl: u32, sh: u16) -> u64 {
    #[cfg(target_feature = "bmi2")]
    if fast_pdep() {
        return with_pdep(sl, sh);
    }
    with_shifts(sl, sh)
}

/// Zen and Zen 2 have BMI2 but run PDEP in microcode. Builds for x86-64-v3 have BMI2 on, so checking for it while
/// compiling is not enough.
#[cfg(target_feature = "bmi2")]
#[inline(always)]
fn fast_pdep() -> bool {
    static FAST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FAST.get_or_init(|| {
        let id = __cpuid(0);
        pdep_is_fast([id.ebx, id.edx, id.ecx], __cpuid(1).eax)
    })
}

/// `vendor` is EBX, EDX, ECX of CPUID leaf 0, `version` is EAX of leaf 1.
#[cfg(any(target_feature = "bmi2", test))]
fn pdep_is_fast(vendor: [u32; 3], version: u32) -> bool {
    let amd = vendor.map(u32::to_le_bytes) == [*b"Auth", *b"enti", *b"cAMD"];
    !amd || (version >> 20) & 0xff >= 10 // family 19h (Zen 3) and newer
}

#[cfg(target_feature = "bmi2")]
#[inline(always)]
fn with_pdep(sl: u32, sh: u16) -> u64 {
    // SAFETY: only compiled when the whole build has BMI2.
    unsafe { _pdep_u64(sl as u64, 0x0F0F_0F0F_0F0F_0F0F) | _pdep_u64(sh as u64, 0x3030_3030_3030_3030) }
}

#[inline(always)]
fn with_shifts(sl: u32, sh: u16) -> u64 {
    let mut out = [0u8; 8];
    for (ib, o) in out.iter_mut().enumerate() {
        *o = (((sl >> (4 * ib)) & 0xF) | (((sh as u32 >> (2 * ib)) & 3) << 4)) as u8;
    }
    u64::from_le_bytes(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value of `sh`, and every value of each half of `sl`: each output byte depends on 4 bits of `sl` and
    /// 2 of `sh`, so this covers all there is.
    #[cfg(target_feature = "bmi2")]
    #[test]
    fn both_ways_give_the_same_bytes() {
        for v in 0..=u16::MAX {
            let mixed = (v as u32).wrapping_mul(0x9E37_79B1);
            for (sl, sh) in [(mixed, v), (v as u32, !v), ((v as u32) << 16, v.rotate_left(5))] {
                assert_eq!(with_pdep(sl, sh), with_shifts(sl, sh), "sl {sl:#x} sh {sh:#x}");
            }
        }
    }

    #[test]
    fn scales_land_in_their_places() {
        assert_eq!(with_shifts(0x7654_3210, 0b11_10_01_00_11_10_01_00).to_le_bytes(), [0, 17, 34, 51, 4, 21, 38, 55]);
    }

    #[test]
    fn only_zen_and_zen_2_go_around_pdep() {
        let amd = [*b"Auth", *b"enti", *b"cAMD"].map(u32::from_le_bytes);
        let intel = [*b"Genu", *b"ineI", *b"ntel"].map(u32::from_le_bytes);
        assert!(!pdep_is_fast(amd, 0x0080_0F11)); // Zen, Ryzen 7 1700
        assert!(!pdep_is_fast(amd, 0x0086_0F01)); // Zen 2, Ryzen 5 4600H
        assert!(pdep_is_fast(amd, 0x00A2_0F10)); // Zen 3, Ryzen 7 5800X
        assert!(pdep_is_fast(intel, 0x000A_0655)); // Core i7-10700K
    }
}
