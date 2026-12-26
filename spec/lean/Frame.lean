set_option maxRecDepth 100000
set_option maxHeartbeats 800000
set_option linter.unusedSimpArgs false

namespace Frame

abbrev Bytes := List UInt8

def crc32cPoly : UInt32 := 0x82F63B78

def crc32cBit (c : UInt32) : UInt32 :=
  if c &&& 1 == 1 then (c >>> 1) ^^^ crc32cPoly else c >>> 1

def crc32cBits : Nat → UInt32 → UInt32
  | 0, c => c
  | n + 1, c => crc32cBits n (crc32cBit c)

def crc32cByte (crc : UInt32) (b : UInt8) : UInt32 :=
  crc32cBits 8 (crc ^^^ b.toUInt32)

def crc32cUpdate (crc : UInt32) : Bytes → UInt32
  | [] => crc
  | b :: rest => crc32cUpdate (crc32cByte crc b) rest

def crc32c (bs : Bytes) : UInt32 :=
  crc32cUpdate 0xFFFFFFFF bs ^^^ 0xFFFFFFFF

theorem crc32c_test_vector :
    crc32c [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39] = 0xE3069283 := by
  decide

def packU32 (b0 b1 b2 b3 : UInt8) : UInt32 :=
  b0.toUInt32 ||| (b1.toUInt32 <<< 8) ||| (b2.toUInt32 <<< 16) ||| (b3.toUInt32 <<< 24)

theorem pack_u32_toLe (n : UInt32) :
    packU32 n.toUInt8 (n >>> 8).toUInt8 (n >>> 16).toUInt8 (n >>> 24).toUInt8 = n := by
  apply UInt32.toNat_inj.mp
  simp [packU32, UInt32.toNat_or, UInt32.toNat_shiftLeft, UInt8.toNat_toUInt32,
        UInt32.toNat_toUInt8, UInt32.toNat_shiftRight, Nat.shiftRight_eq_div_pow,
        Nat.shiftLeft_eq]
  have hn : n.toNat < 4294967296 := n.toNat_lt
  let a0 := n.toNat % 256
  let a1 := n.toNat / 256 % 256
  let a2 := n.toNat / 65536 % 256
  let a3 := n.toNat / 16777216 % 256
  change a0 ||| a1 * 256 % 4294967296 ||| a2 * 65536 % 4294967296 ||| a3 * 16777216 % 4294967296 = n.toNat
  have ha0 : a0 < 256 := Nat.mod_lt _ (by decide)
  have ha1 : a1 < 256 := Nat.mod_lt _ (by decide)
  have ha2 : a2 < 256 := Nat.mod_lt _ (by decide)
  have ha3 : a3 < 256 := Nat.mod_lt _ (by decide)
  have hmod1 : a1 * 256 % 4294967296 = a1 * 256 := Nat.mod_eq_of_lt (by omega)
  have hmod2 : a2 * 65536 % 4294967296 = a2 * 65536 := Nat.mod_eq_of_lt (by omega)
  have hmod3 : a3 * 16777216 % 4294967296 = a3 * 16777216 := Nat.mod_eq_of_lt (by omega)
  rw [hmod1, hmod2, hmod3]
  have h01 : a0 ||| a1 * 256 = a0 + a1 * 256 := by
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 8) (b := a0) (a := a1) ha0
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm] using this.symm
  have h012a : a0 + a1 * 256 < 65536 := by omega
  have h012 : (a0 ||| a1 * 256) ||| a2 * 65536 = a0 + a1 * 256 + a2 * 65536 := by
    rw [h01]
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 16) (b := a0 + a1 * 256) (a := a2) h012a
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm, Nat.add_assoc] using this.symm
  have h0123a : a0 + a1 * 256 + a2 * 65536 < 16777216 := by omega
  have h0123 : ((a0 ||| a1 * 256) ||| a2 * 65536) ||| a3 * 16777216 =
      a0 + a1 * 256 + a2 * 65536 + a3 * 16777216 := by
    rw [h012]
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 24) (b := a0 + a1 * 256 + a2 * 65536) (a := a3) h0123a
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm, Nat.add_assoc] using this.symm
  rw [h0123]
  have hdiv1 : n.toNat / 256 / 256 = n.toNat / 65536 := Nat.div_div_eq_div_mul n.toNat 256 256
  have hdiv2 : n.toNat / 65536 / 256 = n.toNat / 16777216 := Nat.div_div_eq_div_mul n.toNat 65536 256
  have hdiv3 : n.toNat / 16777216 / 256 = n.toNat / 4294967296 := Nat.div_div_eq_div_mul n.toNat 16777216 256
  have htop : n.toNat / 4294967296 = 0 := Nat.div_eq_of_lt hn
  have e1 := Nat.mod_add_div n.toNat 256
  have e2 := Nat.mod_add_div (n.toNat / 256) 256
  have e3 := Nat.mod_add_div (n.toNat / 65536) 256
  have e4 := Nat.mod_add_div (n.toNat / 16777216) 256
  change n.toNat % 256 + n.toNat / 256 % 256 * 256 + n.toNat / 65536 % 256 * 65536 +
      n.toNat / 16777216 % 256 * 16777216 = n.toNat
  omega

theorem u64_from_u32 (n : UInt64) :
    n.toUInt32.toUInt64 ||| ((n >>> 32).toUInt32.toUInt64 <<< 32) = n := by
  apply UInt64.toNat_inj.mp
  simp [UInt64.toNat_or, UInt64.toNat_shiftLeft, UInt32.toNat_toUInt64, UInt64.toNat_toUInt32,
        UInt64.toNat_shiftRight, Nat.shiftRight_eq_div_pow, Nat.shiftLeft_eq]
  have hn : n.toNat < 18446744073709551616 := n.toNat_lt
  have hprod : 4294967296 * 4294967296 = 18446744073709551616 := by decide
  have hhi : n.toNat / 4294967296 < 4294967296 := Nat.div_lt_of_lt_mul (by omega)
  have hhimod : n.toNat / 4294967296 % 4294967296 = n.toNat / 4294967296 :=
    Nat.mod_eq_of_lt hhi
  rw [hhimod]
  have hlo : n.toNat % 4294967296 < 4294967296 := Nat.mod_lt _ (by decide)
  have hmod : (n.toNat / 4294967296 * 4294967296) % 18446744073709551616 =
      n.toNat / 4294967296 * 4294967296 := by
    apply Nat.mod_eq_of_lt
    omega
  rw [hmod]
  have hor : n.toNat % 4294967296 ||| n.toNat / 4294967296 * 4294967296 =
      n.toNat % 4294967296 + n.toNat / 4294967296 * 4294967296 := by
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 32) (b := n.toNat % 4294967296)
      (a := n.toNat / 4294967296) hlo
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm] using this.symm
  rw [hor]
  simpa [Nat.mul_comm] using Nat.mod_add_div n.toNat 4294967296

def encodeU32 (n : UInt32) : Bytes :=
  [n.toUInt8, (n >>> 8).toUInt8, (n >>> 16).toUInt8, (n >>> 24).toUInt8]

def decodeU32 : Bytes → Option (UInt32 × Bytes)
  | b0 :: b1 :: b2 :: b3 :: rest => some (packU32 b0 b1 b2 b3, rest)
  | _ => none

def encodeU64 (n : UInt64) : Bytes :=
  encodeU32 n.toUInt32 ++ encodeU32 (n >>> 32).toUInt32

def decodeU64 (bs : Bytes) : Option (UInt64 × Bytes) :=
  match decodeU32 bs with
  | none => none
  | some (lo, rest) =>
    match decodeU32 rest with
    | none => none
    | some (hi, rest') => some (lo.toUInt64 ||| (hi.toUInt64 <<< 32), rest')

def encodeI64 (n : Int64) : Bytes :=
  encodeU64 n.toUInt64

def decodeI64 (bs : Bytes) : Option (Int64 × Bytes) :=
  match decodeU64 bs with
  | none => none
  | some (u, rest) => some (u.toInt64, rest)

def takeBytes : Nat → Bytes → Option (Bytes × Bytes)
  | 0, bs => some ([], bs)
  | _ + 1, [] => none
  | n + 1, b :: rest =>
    match takeBytes n rest with
    | some (taken, rest') => some (b :: taken, rest')
    | none => none

theorem decodeU32_encode (n : UInt32) (rest : Bytes) :
    decodeU32 (encodeU32 n ++ rest) = some (n, rest) := by
  simp [decodeU32, encodeU32, pack_u32_toLe]

theorem decodeU64_encode (n : UInt64) (rest : Bytes) :
    decodeU64 (encodeU64 n ++ rest) = some (n, rest) := by
  unfold decodeU64 encodeU64
  rw [List.append_assoc]
  simp only [encodeU32, List.cons_append, List.nil_append, decodeU32, pack_u32_toLe]
  exact congrArg (fun x => some (x, rest)) (u64_from_u32 n)

theorem int64_roundtrip (n : Int64) : n.toUInt64.toInt64 = n := rfl

theorem decodeI64_encode (n : Int64) (rest : Bytes) :
    decodeI64 (encodeI64 n ++ rest) = some (n, rest) := by
  unfold decodeI64 encodeI64
  rw [decodeU64_encode]
  simp [int64_roundtrip]

theorem takeBytes_append (xs ys : Bytes) :
    takeBytes xs.length (xs ++ ys) = some (xs, ys) := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp [List.length, List.cons_append, takeBytes, ih]

theorem encodeU32_length (n : UInt32) : (encodeU32 n).length = 4 := rfl

theorem encodeU64_length (n : UInt64) : (encodeU64 n).length = 8 := by
  simp [encodeU64, encodeU32_length]

theorem encodeI64_length (n : Int64) : (encodeI64 n).length = 8 :=
  encodeU64_length n.toUInt64

theorem nat_toUInt32_toNat (n : Nat) (h : n < 4294967296) : n.toUInt32.toNat = n := by
  rw [Nat.toUInt32, UInt32.toNat_ofNat']
  exact Nat.mod_eq_of_lt h

theorem pack_toNat (b0 b1 b2 b3 : UInt8) :
    (packU32 b0 b1 b2 b3).toNat =
      b0.toNat + b1.toNat * 256 + b2.toNat * 65536 + b3.toNat * 16777216 := by
  simp [packU32, UInt32.toNat_or, UInt32.toNat_shiftLeft, UInt8.toNat_toUInt32, Nat.shiftLeft_eq]
  have ha0 : b0.toNat < 256 := b0.toNat_lt
  have ha1 : b1.toNat < 256 := b1.toNat_lt
  have ha2 : b2.toNat < 256 := b2.toNat_lt
  have ha3 : b3.toNat < 256 := b3.toNat_lt
  have hmod1 : b1.toNat * 256 % 4294967296 = b1.toNat * 256 := Nat.mod_eq_of_lt (by omega)
  have hmod2 : b2.toNat * 65536 % 4294967296 = b2.toNat * 65536 := Nat.mod_eq_of_lt (by omega)
  have hmod3 : b3.toNat * 16777216 % 4294967296 = b3.toNat * 16777216 := Nat.mod_eq_of_lt (by omega)
  rw [hmod1, hmod2, hmod3]
  have h01 : b0.toNat ||| b1.toNat * 256 = b0.toNat + b1.toNat * 256 := by
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 8) (b := b0.toNat) (a := b1.toNat) ha0
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm] using this.symm
  have h012a : b0.toNat + b1.toNat * 256 < 65536 := by omega
  have h012 : (b0.toNat ||| b1.toNat * 256) ||| b2.toNat * 65536 =
      b0.toNat + b1.toNat * 256 + b2.toNat * 65536 := by
    rw [h01]
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 16) (b := b0.toNat + b1.toNat * 256) (a := b2.toNat)
      h012a
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm, Nat.add_assoc] using this.symm
  have h0123a : b0.toNat + b1.toNat * 256 + b2.toNat * 65536 < 16777216 := by omega
  have h0123 :
      ((b0.toNat ||| b1.toNat * 256) ||| b2.toNat * 65536) ||| b3.toNat * 16777216 =
        b0.toNat + b1.toNat * 256 + b2.toNat * 65536 + b3.toNat * 16777216 := by
    rw [h012]
    have := Nat.shiftLeft_add_eq_or_of_lt (i := 24)
      (b := b0.toNat + b1.toNat * 256 + b2.toNat * 65536) (a := b3.toNat) h0123a
    simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm, Nat.add_assoc] using this.symm
  rw [h0123]

theorem pack_bytes (b0 b1 b2 b3 : UInt8) :
    (packU32 b0 b1 b2 b3).toUInt8 = b0 ∧
      ((packU32 b0 b1 b2 b3) >>> 8).toUInt8 = b1 ∧
        ((packU32 b0 b1 b2 b3) >>> 16).toUInt8 = b2 ∧
          ((packU32 b0 b1 b2 b3) >>> 24).toUInt8 = b3 := by
  have ht := pack_toNat b0 b1 b2 b3
  have h0 : b0.toNat < 256 := b0.toNat_lt
  have h1 : b1.toNat < 256 := b1.toNat_lt
  have h2 : b2.toNat < 256 := b2.toNat_lt
  have h3 : b3.toNat < 256 := b3.toNat_lt
  refine ⟨?_, ?_, ?_, ?_⟩
  · apply UInt8.toNat_inj.mp
    simp [UInt32.toNat_toUInt8, ht]
    omega
  · apply UInt8.toNat_inj.mp
    simp [UInt32.toNat_toUInt8, UInt32.toNat_shiftRight, Nat.shiftRight_eq_div_pow, ht]
    omega
  · apply UInt8.toNat_inj.mp
    simp [UInt32.toNat_toUInt8, UInt32.toNat_shiftRight, Nat.shiftRight_eq_div_pow, ht]
    omega
  · apply UInt8.toNat_inj.mp
    simp [UInt32.toNat_toUInt8, UInt32.toNat_shiftRight, Nat.shiftRight_eq_div_pow, ht]
    omega

theorem u64_join_toNat (lo hi : UInt32) :
    (lo.toUInt64 ||| (hi.toUInt64 <<< 32)).toNat = lo.toNat + hi.toNat * 4294967296 := by
  simp [UInt64.toNat_or, UInt64.toNat_shiftLeft, UInt32.toNat_toUInt64, Nat.shiftLeft_eq]
  have hlo : lo.toNat < 4294967296 := lo.toNat_lt
  have hhi : hi.toNat < 4294967296 := hi.toNat_lt
  have hmod : hi.toNat * 4294967296 % 18446744073709551616 = hi.toNat * 4294967296 :=
    Nat.mod_eq_of_lt (by omega)
  rw [hmod]
  have := Nat.shiftLeft_add_eq_or_of_lt (i := 32) (b := lo.toNat) (a := hi.toNat) hlo
  simpa [Nat.shiftLeft_eq, Nat.or_comm, Nat.add_comm] using this.symm

theorem u64_lo (lo hi : UInt32) :
    (lo.toUInt64 ||| (hi.toUInt64 <<< 32)).toUInt32 = lo := by
  apply UInt32.toNat_inj.mp
  rw [UInt64.toNat_toUInt32, u64_join_toNat]
  have : lo.toNat < 4294967296 := lo.toNat_lt
  omega

theorem u64_hi (lo hi : UInt32) :
    ((lo.toUInt64 ||| (hi.toUInt64 <<< 32)) >>> 32).toUInt32 = hi := by
  apply UInt32.toNat_inj.mp
  rw [UInt64.toNat_toUInt32, UInt64.toNat_shiftRight, u64_join_toNat]
  simp [Nat.shiftRight_eq_div_pow]
  have hlo : lo.toNat < 4294967296 := lo.toNat_lt
  have hhi : hi.toNat < 4294967296 := hi.toNat_lt
  have hdiv : (lo.toNat + hi.toNat * 4294967296) / 4294967296 = hi.toNat := by
    rw [Nat.add_mul_div_right _ _ (by decide)]
    simp [Nat.div_eq_of_lt hlo]
  have hmod : hi.toNat % 4294967296 = hi.toNat := Nat.mod_eq_of_lt hhi
  omega

theorem decodeU32_sound (bs : Bytes) (n : UInt32) (rest : Bytes)
    (h : decodeU32 bs = some (n, rest)) :
    bs = encodeU32 n ++ rest := by
  match bs with
  | b0 :: b1 :: b2 :: b3 :: rest' =>
    simp [decodeU32] at h
    cases h
    rename_i hn hr
    subst hn
    subst hr
    have hb := pack_bytes b0 b1 b2 b3
    simp [encodeU32, hb.1, hb.2.1, hb.2.2.1, hb.2.2.2]
  | [] =>
    simp [decodeU32] at h
  | [_] =>
    simp [decodeU32] at h
  | [_, _] =>
    simp [decodeU32] at h
  | [_, _, _] =>
    simp [decodeU32] at h

theorem decodeU64_sound (bs : Bytes) (n : UInt64) (rest : Bytes)
    (h : decodeU64 bs = some (n, rest)) :
    bs = encodeU64 n ++ rest := by
  unfold decodeU64 at h
  cases h32 : decodeU32 bs with
  | none =>
    simp [h32] at h
  | some p =>
    rcases p with ⟨lo, mid⟩
    simp [h32] at h
    cases h32' : decodeU32 mid with
    | none =>
      simp [h32'] at h
    | some q =>
      rcases q with ⟨hi, rest'⟩
      simp [h32'] at h
      cases h
      rename_i hn hr
      have hbs := decodeU32_sound bs lo mid h32
      have hmid := decodeU32_sound mid hi rest' h32'
      have hlo : n.toUInt32 = lo := by
        rw [← hn]
        exact u64_lo lo hi
      have hhi : (n >>> 32).toUInt32 = hi := by
        rw [← hn]
        exact u64_hi lo hi
      simp [encodeU64, hbs, hmid, ← hr, List.append_assoc, hlo, hhi]

theorem decodeI64_sound (bs : Bytes) (n : Int64) (rest : Bytes)
    (h : decodeI64 bs = some (n, rest)) :
    bs = encodeI64 n ++ rest := by
  unfold decodeI64 at h
  cases h64 : decodeU64 bs with
  | none =>
    simp [h64] at h
  | some p =>
    rcases p with ⟨u, rest'⟩
    simp [h64] at h
    cases h
    rename_i hn hr
    subst hn
    subst hr
    have hbs := decodeU64_sound bs u rest' h64
    simp [encodeI64, hbs, int64_roundtrip]

theorem takeBytes_sound (n : Nat) (bs taken rest : Bytes)
    (h : takeBytes n bs = some (taken, rest)) :
    bs = taken ++ rest ∧ taken.length = n := by
  induction n generalizing bs taken rest with
  | zero =>
    simp [takeBytes] at h
    cases h
    rename_i htaken hbs
    subst htaken
    subst hbs
    simp
  | succ n ih =>
    match bs with
    | [] =>
      simp [takeBytes] at h
    | b :: bs' =>
      simp [takeBytes] at h
      cases ht : takeBytes n bs' with
      | none =>
        simp [ht] at h
      | some p =>
        rcases p with ⟨taken', rest'⟩
        simp [ht] at h
        cases h
        rename_i htaken hrest
        subst htaken
        subst hrest
        have ih' := ih bs' taken' rest' ht
        simp [ih'.1, ih'.2]

def u32Max : Nat := 4294967296

def strBytes (s : String) : Bytes :=
  s.toUTF8.data.toList

def strFits (s : String) : Bool :=
  decide ((strBytes s).length < u32Max)

def tsFits (t : Int) : Bool :=
  t.toInt64.toInt == t

theorem strBytes_toByteArray (s : String) : (strBytes s).toByteArray = s.toUTF8 := by
  apply ByteArray.ext
  simp [strBytes, List.data_toByteArray]

theorem string_fromUTF8_toUTF8 (s : String) : String.fromUTF8? s.toUTF8 = some s := by
  unfold String.fromUTF8? String.toUTF8 String.fromUTF8
  simp [s.isValidUTF8]

theorem ts_roundtrip (t : Int) (h : tsFits t = true) : t.toInt64.toInt = t := by
  simpa [tsFits] using h

def encodeTs (t : Int) : Bytes :=
  encodeI64 t.toInt64

def decodeTs (bs : Bytes) : Option (Int × Bytes) :=
  match decodeI64 bs with
  | none => none
  | some (v, rest) => some (v.toInt, rest)

theorem decodeTs_encode (t : Int) (h : tsFits t = true) (rest : Bytes) :
    decodeTs (encodeTs t ++ rest) = some (t, rest) := by
  simp [decodeTs, encodeTs, decodeI64_encode, ts_roundtrip t h]

theorem decodeTs_sound (bs : Bytes) (t : Int) (rest : Bytes)
    (h : decodeTs bs = some (t, rest)) :
    bs = encodeTs t ++ rest ∧ tsFits t = true := by
  unfold decodeTs at h
  cases hi : decodeI64 bs with
  | none =>
    simp [hi] at h
  | some p =>
    rcases p with ⟨v, rest'⟩
    simp [hi] at h
    cases h
    rename_i ht hr
    subst ht
    subst hr
    have hbs := decodeI64_sound bs v rest' hi
    refine ⟨?_, ?_⟩
    · simp [encodeTs, hbs]
    · simp [tsFits, int64_roundtrip]

def encodeString (s : String) : Bytes :=
  encodeU32 (strBytes s).length.toUInt32 ++ strBytes s

def decodeString (bs : Bytes) : Option (String × Bytes) :=
  match decodeU32 bs with
  | none => none
  | some (n, rest) =>
    match takeBytes n.toNat rest with
    | none => none
    | some (raw, rest') =>
      match String.fromUTF8? raw.toByteArray with
      | none => none
      | some s => some (s, rest')

theorem decodeString_encode (s : String) (h : strFits s = true) (rest : Bytes) :
    decodeString (encodeString s ++ rest) = some (s, rest) := by
  have hlen : (strBytes s).length < u32Max := of_decide_eq_true (by simpa [strFits] using h)
  unfold decodeString encodeString
  rw [List.append_assoc]
  rw [decodeU32_encode]
  simp [nat_toUInt32_toNat _ hlen, takeBytes_append, strBytes_toByteArray]
  rw [show s.toByteArray = s.toUTF8 from rfl, string_fromUTF8_toUTF8 s]

theorem decodeString_sound (bs : Bytes) (s : String) (rest : Bytes)
    (h : decodeString bs = some (s, rest)) :
    bs = encodeString s ++ rest ∧ strFits s = true := by
  unfold decodeString at h
  cases h32 : decodeU32 bs with
  | none =>
    simp [h32] at h
  | some p =>
    rcases p with ⟨n, afterLen⟩
    simp [h32] at h
    cases htake : takeBytes n.toNat afterLen with
    | none =>
      simp [htake] at h
    | some q =>
      rcases q with ⟨raw, afterRaw⟩
      simp [htake] at h
      cases hutf : String.fromUTF8? raw.toByteArray with
      | none =>
        simp [hutf] at h
      | some s' =>
        simp [hutf] at h
        cases h
        rename_i hs hr
        subst hs
        subst hr
        have hbs := decodeU32_sound bs n afterLen h32
        have htake' := takeBytes_sound n.toNat afterLen raw afterRaw htake
        have hraw : raw.toByteArray = s'.toUTF8 := by
          have hsome : String.fromUTF8? raw.toByteArray = some s' := hutf
          unfold String.fromUTF8? String.fromUTF8 at hsome
          split at hsome
          · cases hsome
            rfl
          · cases hsome
        have hbytes : raw = strBytes s' := by
          have hd := congrArg ByteArray.data (hraw.trans (strBytes_toByteArray s').symm)
          have := congrArg Array.toList hd
          simpa [strBytes] using this
        have hlen : raw.length = n.toNat := htake'.2
        have hfit : (strBytes s').length < u32Max := by
          have hnlt : n.toNat < u32Max := by
            simpa [u32Max] using n.toNat_lt
          rw [← hbytes, hlen]
          exact hnlt
        refine ⟨?_, by simp [strFits, hfit]⟩
        have hn : n = (strBytes s').length.toUInt32 := by
          apply UInt32.toNat_inj.mp
          have hlt : (strBytes s').length < 4294967296 := by
            simpa [u32Max] using hfit
          simp [nat_toUInt32_toNat _ hlt, ← hlen, hbytes]
        simp [encodeString, hbs, htake'.1, hbytes, hn]

def encodeOptString : Option String → Bytes
  | none => [0]
  | some s => 1 :: encodeString s

def decodeOptString : Bytes → Option (Option String × Bytes)
  | [] => none
  | tag :: rest =>
    if tag == 0 then
      some (none, rest)
    else if tag == 1 then
      match decodeString rest with
      | none => none
      | some (s, rest') => some (some s, rest')
    else
      none

def optStrFits : Option String → Bool
  | none => true
  | some s => strFits s

theorem decodeOptString_encode (v : Option String) (h : optStrFits v = true) (rest : Bytes) :
    decodeOptString (encodeOptString v ++ rest) = some (v, rest) := by
  cases v with
  | none =>
    simp [decodeOptString, encodeOptString]
  | some s =>
    simp [optStrFits] at h
    simp [decodeOptString, encodeOptString, decodeString_encode s h rest]

theorem decodeOptString_sound (bs : Bytes) (v : Option String) (rest : Bytes)
    (h : decodeOptString bs = some (v, rest)) :
    bs = encodeOptString v ++ rest ∧ optStrFits v = true := by
  match bs with
  | [] =>
    simp [decodeOptString] at h
  | tag :: rest0 =>
    simp [decodeOptString] at h
    split at h
    · cases h
      simp_all [encodeOptString, optStrFits]
    · split at h
      · cases hs : decodeString rest0 with
        | none =>
          simp [hs] at h
        | some p =>
          rcases p with ⟨s, rest'⟩
          simp [hs] at h
          cases h
          rename_i hv hr
          subst hv
          subst hr
          have hsnd := decodeString_sound rest0 s rest' hs
          simp_all [encodeOptString, optStrFits]
      · cases h

structure Event where
  seq : UInt64
  timestamp : Int64
  payload : Bytes
  deriving DecidableEq, Repr

def maxFrameLen : Nat := 16777216

def frameHeadLen : Nat := 8

def frameTailLen : Nat := 4

def eventHeadLen : Nat := 20

def maxPayload : Nat := 16777171

def encodeEvent (e : Event) : Bytes :=
  encodeU64 e.seq ++ encodeI64 e.timestamp ++ encodeU32 e.payload.length.toUInt32 ++ e.payload

def decodeEvent (bs : Bytes) : Option (Event × Bytes) :=
  match decodeU64 bs with
  | none => none
  | some (seq, r1) =>
    match decodeI64 r1 with
    | none => none
    | some (timestamp, r2) =>
      match decodeU32 r2 with
      | none => none
      | some (plen, r3) =>
        match takeBytes plen.toNat r3 with
        | none => none
        | some (payload, rest) => some ({ seq, timestamp, payload }, rest)

def encodeEvents : List Event → Bytes
  | [] => []
  | e :: rest => encodeEvent e ++ encodeEvents rest

def decodeEvents : Nat → Bytes → Option (List Event × Bytes)
  | 0, bs => some ([], bs)
  | n + 1, bs =>
    match decodeEvent bs with
    | none => none
    | some (e, rest) =>
      match decodeEvents n rest with
      | none => none
      | some (es, rest') => some (e :: es, rest')

def frameBody (events : List Event) : Bytes :=
  encodeU32 events.length.toUInt32 ++ encodeEvents events

def withCrc (bs : Bytes) : Bytes := bs ++ encodeU32 (crc32c bs)

def frameHead (len : UInt32) : Bytes := withCrc (encodeU32 len)

def encodeFrame (events : List Event) : Bytes :=
  let body := frameBody events
  frameHead body.length.toUInt32 ++ withCrc body

def encodeFrames : List (List Event) → Bytes
  | [] => []
  | b :: rest => encodeFrame b ++ encodeFrames rest

def FrameFits (events : List Event) : Prop :=
  events ≠ [] ∧ (frameBody events).length ≤ maxFrameLen

inductive Damage where
  | badLengthChecksum
  | badLength
  | badChecksum
  | badBody
  deriving DecidableEq, Repr

inductive FrameRead where
  | eof
  | torn
  | corrupt (damage : Damage)
  | got (events : List Event) (rest : Bytes)
  deriving DecidableEq, Repr

def decodeFrameBody (body : Bytes) : Option (List Event) :=
  match decodeU32 body with
  | none => none
  | some (count, rest) =>
    if count = 0 then none
    else
      match decodeEvents count.toNat rest with
      | some (events, []) => some events
      | _ => none

def readFrame (bs : Bytes) : FrameRead :=
  if bs = [] then .eof
  else
    match decodeU32 bs with
    | none => .torn
    | some (len, r1) =>
      match decodeU32 r1 with
      | none => .torn
      | some (lenCrc, r2) =>
        if lenCrc ≠ crc32c (encodeU32 len) then .corrupt .badLengthChecksum
        else if len.toNat < 4 ∨ maxFrameLen < len.toNat then .corrupt .badLength
        else
          match takeBytes len.toNat r2 with
          | none => .torn
          | some (body, r3) =>
            match decodeU32 r3 with
            | none => .torn
            | some (bodyCrc, rest) =>
              if bodyCrc ≠ crc32c body then .corrupt .badChecksum
              else
                match decodeFrameBody body with
                | none => .corrupt .badBody
                | some events => .got events rest

inductive Tail where
  | clean
  | torn
  | corrupt (damage : Damage)
  deriving DecidableEq, Repr

structure Recovery where
  batches : List (List Event)
  validBytes : Nat
  tail : Tail
  deriving DecidableEq, Repr

def scanFuel : Nat → Bytes → Recovery
  | 0, _ => ⟨[], 0, .clean⟩
  | fuel + 1, bs =>
    match readFrame bs with
    | .eof => ⟨[], 0, .clean⟩
    | .torn => ⟨[], 0, .torn⟩
    | .corrupt damage => ⟨[], 0, .corrupt damage⟩
    | .got events rest =>
      let later := scanFuel fuel rest
      ⟨events :: later.batches, bs.length - rest.length + later.validBytes, later.tail⟩

def scan (bs : Bytes) : Recovery := scanFuel (bs.length + 1) bs

inductive Opened where
  | ready (batches : List (List Event)) (kept : Bytes)
  | halted (batches : List (List Event)) (offset : Nat) (damage : Damage)
  deriving DecidableEq, Repr

def openLog (bs : Bytes) : Opened :=
  let r := scan bs
  match r.tail with
  | .clean => .ready r.batches (bs.take r.validBytes)
  | .torn => .ready r.batches (bs.take r.validBytes)
  | .corrupt damage => .halted r.batches r.validBytes damage

theorem decodeU32_none_iff (bs : Bytes) : decodeU32 bs = none ↔ bs.length < 4 := by
  match bs with
  | [] => simp [decodeU32]
  | [_] => simp [decodeU32]
  | [_, _] => simp [decodeU32]
  | [_, _, _] => simp [decodeU32]
  | _ :: _ :: _ :: _ :: rest => simp [decodeU32]

theorem takeBytes_none_iff (n : Nat) (bs : Bytes) : takeBytes n bs = none ↔ bs.length < n := by
  induction n generalizing bs with
  | zero => simp [takeBytes]
  | succ n ih =>
    cases bs with
    | nil => simp [takeBytes]
    | cons b rest =>
      have h := ih rest
      cases ht : takeBytes n rest with
      | none => simp [takeBytes, ht, h.mp ht]
      | some p =>
        have : ¬ rest.length < n := fun hl => by rw [h.mpr hl] at ht; cases ht
        simp [takeBytes, ht, this]

theorem encodeEvent_length (e : Event) :
    (encodeEvent e).length = eventHeadLen + e.payload.length := by
  simp [encodeEvent, encodeU64_length, encodeI64_length, encodeU32_length, eventHeadLen]
  omega

theorem decodeEvent_encode (e : Event) (hp : e.payload.length < 4294967296) (rest : Bytes) :
    decodeEvent (encodeEvent e ++ rest) = some (e, rest) := by
  simp only [decodeEvent, encodeEvent, List.append_assoc, decodeU64_encode, decodeI64_encode,
    decodeU32_encode, nat_toUInt32_toNat _ hp, takeBytes_append]

theorem decodeEvent_sound (bs : Bytes) (e : Event) (rest : Bytes)
    (h : decodeEvent bs = some (e, rest)) : bs = encodeEvent e ++ rest := by
  unfold decodeEvent at h
  split at h; · cases h
  rename_i seq r1 h1
  split at h; · cases h
  rename_i ts r2 h2
  split at h; · cases h
  rename_i plen r3 h3
  split at h; · cases h
  rename_i payload r4 h4
  simp only [Option.some.injEq, Prod.mk.injEq] at h
  obtain ⟨rfl, rfl⟩ := h
  have t := takeBytes_sound _ _ _ _ h4
  have hn : payload.length.toUInt32 = plen := by
    apply UInt32.toNat_inj.mp
    rw [t.2, nat_toUInt32_toNat _ plen.toNat_lt]
  rw [decodeU64_sound _ _ _ h1, decodeI64_sound _ _ _ h2, decodeU32_sound _ _ _ h3, t.1]
  simp [encodeEvent, hn, List.append_assoc]

theorem encodeEvents_length_ge (events : List Event) :
    events.length ≤ (encodeEvents events).length := by
  induction events with
  | nil => simp [encodeEvents]
  | cons e es ih => simp [encodeEvents, encodeEvent_length, eventHeadLen]; omega

theorem payload_le_encodeEvents (events : List Event) (e : Event) (he : e ∈ events) :
    e.payload.length ≤ (encodeEvents events).length := by
  induction events with
  | nil => cases he
  | cons x xs ih =>
    simp only [encodeEvents, List.length_append, encodeEvent_length]
    rcases List.mem_cons.mp he with rfl | he
    · omega
    · have := ih he; omega

theorem decodeEvents_encode (events : List Event)
    (hp : ∀ e ∈ events, e.payload.length < 4294967296) (rest : Bytes) :
    decodeEvents events.length (encodeEvents events ++ rest) = some (events, rest) := by
  induction events with
  | nil => rfl
  | cons e es ih =>
    simp only [encodeEvents, List.length_cons, decodeEvents, List.append_assoc,
      decodeEvent_encode e (hp e (by simp)), ih fun x hx => hp x (by simp [hx])]

theorem decodeEvents_sound (n : Nat) (bs : Bytes) (events : List Event) (rest : Bytes)
    (h : decodeEvents n bs = some (events, rest)) :
    bs = encodeEvents events ++ rest ∧ events.length = n := by
  induction n generalizing bs events with
  | zero =>
    simp only [decodeEvents, Option.some.injEq, Prod.mk.injEq] at h
    obtain ⟨rfl, rfl⟩ := h
    simp [encodeEvents]
  | succ n ih =>
    unfold decodeEvents at h
    split at h; · cases h
    rename_i e r1 h1
    split at h; · cases h
    rename_i es r2 h2
    simp only [Option.some.injEq, Prod.mk.injEq] at h
    obtain ⟨rfl, rfl⟩ := h
    have t := ih _ _ h2
    rw [decodeEvent_sound _ _ _ h1, t.1]
    simp [encodeEvents, t.2]

theorem frameBody_length (events : List Event) :
    (frameBody events).length = 4 + (encodeEvents events).length := by
  simp [frameBody, encodeU32_length]

theorem withCrc_length (bs : Bytes) : (withCrc bs).length = bs.length + 4 := by
  simp [withCrc, encodeU32_length]

theorem frameHead_length (len : UInt32) : (frameHead len).length = frameHeadLen := by
  simp [frameHead, withCrc_length, encodeU32_length, frameHeadLen]

theorem encodeFrame_length (events : List Event) :
    (encodeFrame events).length = frameHeadLen + (frameBody events).length + frameTailLen := by
  simp only [encodeFrame, List.length_append, frameHead_length, withCrc_length, frameTailLen]
  omega

theorem encodeFrames_append (a b : List (List Event)) :
    encodeFrames (a ++ b) = encodeFrames a ++ encodeFrames b := by
  induction a with
  | nil => rfl
  | cons x xs ih => simp [encodeFrames, ih]

theorem body_length_toNat (events : List Event) (h : (frameBody events).length ≤ maxFrameLen) :
    (frameBody events).length.toUInt32.toNat = (frameBody events).length := by
  have : maxFrameLen = 16777216 := rfl
  exact nat_toUInt32_toNat _ (by omega)

theorem decodeFrameBody_encode (events : List Event) (h : FrameFits events) :
    decodeFrameBody (frameBody events) = some events := by
  have hb := frameBody_length events
  have hn := encodeEvents_length_ge events
  have hm : maxFrameLen = 16777216 := rfl
  have hl := h.2
  have hc := nat_toUInt32_toNat events.length (by omega)
  have h0 : events.length.toUInt32 ≠ 0 := by
    intro hz
    rw [hz] at hc
    exact h.1 (List.eq_nil_of_length_eq_zero hc.symm)
  have hd := decodeEvents_encode events
    (fun e he => by have := payload_le_encodeEvents events e he; omega) []
  rw [List.append_nil] at hd
  simp only [decodeFrameBody, frameBody, decodeU32_encode, h0, ite_false, hc, hd]

theorem decodeFrameBody_sound (body : Bytes) (events : List Event)
    (h : decodeFrameBody body = some events) : body = frameBody events ∧ events ≠ [] := by
  unfold decodeFrameBody at h
  split at h; · cases h
  rename_i count rest hc
  split at h; · cases h
  rename_i h0
  split at h
  · rename_i es hd
    cases h
    have t := decodeEvents_sound _ _ _ _ hd
    have hn : events.length.toUInt32 = count := by
      apply UInt32.toNat_inj.mp
      rw [t.2, nat_toUInt32_toNat _ count.toNat_lt]
    refine ⟨by rw [decodeU32_sound _ _ _ hc, t.1, frameBody, hn, List.append_nil], ?_⟩
    rintro rfl
    exact h0 hn.symm
  · cases h

theorem readFrame_bad_length_checksum (len crc : UInt32) (tail : Bytes)
    (bad : crc ≠ crc32c (encodeU32 len)) :
    readFrame (encodeU32 len ++ (encodeU32 crc ++ tail)) = .corrupt .badLengthChecksum := by
  have h0 : encodeU32 len ++ (encodeU32 crc ++ tail) ≠ [] := by simp [encodeU32]
  unfold readFrame
  rw [ite_eq_right h0]
  simp only [decodeU32_encode]
  rw [ite_eq_left bad]

theorem readFrame_bad_length (len : UInt32) (tail : Bytes)
    (bad : len.toNat < 4 ∨ maxFrameLen < len.toNat) :
    readFrame (frameHead len ++ tail) = .corrupt .badLength := by
  have h0 : encodeU32 len ++ (encodeU32 (crc32c (encodeU32 len)) ++ tail) ≠ [] := by
    simp [encodeU32]
  unfold readFrame frameHead withCrc
  rw [List.append_assoc, ite_eq_right h0]
  simp only [decodeU32_encode, ne_eq, not_true_eq_false, ite_false]
  rw [ite_eq_left bad]

theorem readFrame_body (body : Bytes) (crc : UInt32) (rest : Bytes) (low : 4 ≤ body.length)
    (high : body.length ≤ maxFrameLen) :
    readFrame (frameHead body.length.toUInt32 ++ (body ++ (encodeU32 crc ++ rest))) =
      if crc ≠ crc32c body then .corrupt .badChecksum
      else
        match decodeFrameBody body with
        | none => .corrupt .badBody
        | some events => .got events rest := by
  have hm : maxFrameLen = 16777216 := rfl
  have hn := nat_toUInt32_toNat body.length (by omega)
  have h0 : encodeU32 body.length.toUInt32 ++ (encodeU32 (crc32c (encodeU32 body.length.toUInt32)) ++
      (body ++ (encodeU32 crc ++ rest))) ≠ [] := by
    simp [encodeU32]
  have hr : ¬ (body.length < 4 ∨ maxFrameLen < body.length) := by omega
  unfold readFrame frameHead withCrc
  rw [List.append_assoc, ite_eq_right h0]
  simp only [decodeU32_encode, ne_eq, not_true_eq_false, ite_false, hn, hr, takeBytes_append]

theorem frame_roundtrip (events : List Event) (h : FrameFits events) (rest : Bytes) :
    readFrame (encodeFrame events ++ rest) = .got events rest := by
  have low : 4 ≤ (frameBody events).length := by rw [frameBody_length]; omega
  unfold encodeFrame
  simp only [withCrc, List.append_assoc]
  rw [readFrame_body _ _ _ low h.2, decodeFrameBody_encode events h]
  simp

theorem frame_sound (bs : Bytes) (events : List Event) (rest : Bytes)
    (h : readFrame bs = .got events rest) :
    bs = encodeFrame events ++ rest ∧ FrameFits events := by
  unfold readFrame at h
  split at h; · cases h
  split at h; · cases h
  rename_i len r1 h1
  split at h; · cases h
  rename_i lenCrc r2 h2
  split at h; · cases h
  rename_i hl
  split at h; · cases h
  rename_i hr
  split at h; · cases h
  rename_i body r3 h3
  split at h; · cases h
  rename_i crc r4 h4
  split at h; · cases h
  rename_i hc
  split at h; · cases h
  rename_i es hb
  simp only [FrameRead.got.injEq] at h
  obtain ⟨rfl, rfl⟩ := h
  have t := takeBytes_sound _ _ _ _ h3
  have b := decodeFrameBody_sound _ _ hb
  have hn : body.length.toUInt32 = len := by
    apply UInt32.toNat_inj.mp
    rw [t.2, nat_toUInt32_toNat _ len.toNat_lt]
  have hl := Classical.not_not.mp hl
  have hc := Classical.not_not.mp hc
  refine ⟨?_, b.2, by rw [← b.1, t.2]; omega⟩
  rw [decodeU32_sound _ _ _ h1, decodeU32_sound _ _ _ h2, t.1, decodeU32_sound _ _ _ h4,
    encodeFrame, ← b.1]
  simp only [frameHead, withCrc, hn, hl, hc, List.append_assoc]

def Incomplete (bs : Bytes) : Prop :=
  bs.length < frameHeadLen ∨
    ∃ len rest, bs = frameHead len ++ rest ∧ 4 ≤ len.toNat ∧ len.toNat ≤ maxFrameLen ∧
      rest.length < len.toNat + frameTailLen

theorem readFrame_torn_iff (bs : Bytes) :
    readFrame bs = .torn ↔ bs ≠ [] ∧ Incomplete bs := by
  have hh : frameHeadLen = 8 := rfl
  have ht : frameTailLen = 4 := rfl
  by_cases h0 : bs = []
  · simp [readFrame, h0]
  cases h1 : decodeU32 bs with
  | none =>
    have := (decodeU32_none_iff bs).mp h1
    have short : Incomplete bs := .inl (by omega)
    simp [readFrame, h0, h1, short]
  | some p =>
    obtain ⟨len, r1⟩ := p
    have hs := decodeU32_sound _ _ _ h1
    have hb : bs.length = 4 + r1.length := by rw [hs, List.length_append, encodeU32_length]
    cases h2 : decodeU32 r1 with
    | none =>
      have := (decodeU32_none_iff r1).mp h2
      have short : Incomplete bs := .inl (by omega)
      simp [readFrame, h0, h1, h2, short]
    | some q =>
      obtain ⟨lenCrc, r2⟩ := q
      have hs2 := decodeU32_sound _ _ _ h2
      have hb2 : r1.length = 4 + r2.length := by rw [hs2, List.length_append, encodeU32_length]
      have inc : Incomplete bs ↔ (lenCrc = crc32c (encodeU32 len) ∧ 4 ≤ len.toNat ∧
          len.toNat ≤ maxFrameLen ∧ r2.length < len.toNat + 4) := by
        constructor
        · rintro (h | ⟨len', rest', h, h3⟩)
          · omega
          · unfold frameHead withCrc at h
            rw [h, List.append_assoc, decodeU32_encode] at h1
            simp only [Option.some.injEq, Prod.mk.injEq] at h1
            obtain ⟨rfl, rfl⟩ := h1
            rw [decodeU32_encode] at h2
            simp only [Option.some.injEq, Prod.mk.injEq] at h2
            obtain ⟨rfl, rfl⟩ := h2
            exact ⟨rfl, h3⟩
        · rintro ⟨rfl, h⟩
          exact .inr ⟨len, r2, by rw [hs, hs2, frameHead, withCrc, List.append_assoc], h⟩
      rw [inc]
      unfold readFrame
      simp only [h0, h1, h2, ite_false, ne_eq, not_false_eq_true, true_and]
      by_cases hc : lenCrc = crc32c (encodeU32 len)
      · simp only [hc, not_true_eq_false, ite_false, true_and]
        by_cases hr : len.toNat < 4 ∨ maxFrameLen < len.toNat
        · simp only [hr, ite_true, reduceCtorEq, false_iff]; omega
        · simp only [hr, ite_false]
          cases h3 : takeBytes len.toNat r2 with
          | none =>
            have := (takeBytes_none_iff _ _).mp h3
            simp only [true_iff]; omega
          | some t =>
            obtain ⟨body, r3⟩ := t
            have hb3 := takeBytes_sound _ _ _ _ h3
            have hl : r2.length = len.toNat + r3.length := by
              rw [hb3.1, List.length_append, hb3.2]
            cases h4 : decodeU32 r3 with
            | none =>
              have := (decodeU32_none_iff _).mp h4
              simp only [h4, true_iff]; omega
            | some u =>
              obtain ⟨crc, r4⟩ := u
              have : ¬ r3.length < 4 := fun hlt => by
                rw [(decodeU32_none_iff r3).mpr hlt] at h4; cases h4
              simp only [h4]
              constructor
              · intro h
                split at h
                · cases h
                · split at h <;> cases h
              · omega
      · simp [hc]

theorem cut_frame_torn (events : List Event) (h : FrameFits events) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame events).length) :
    readFrame ((encodeFrame events).take k) = .torn := by
  have hl := encodeFrame_length events
  have hb := body_length_toNat events h.2
  have low : 4 ≤ (frameBody events).length := by rw [frameBody_length]; omega
  have hh : frameHeadLen = 8 := rfl
  have ht : frameTailLen = 4 := rfl
  have hk : ((encodeFrame events).take k).length = k := by rw [List.length_take]; omega
  rw [readFrame_torn_iff]
  refine ⟨fun he => by rw [he] at hk; simp at hk; omega, ?_⟩
  by_cases h8 : k < 8
  · exact .inl (by omega)
  · refine .inr ⟨(frameBody events).length.toUInt32,
      (withCrc (frameBody events)).take (k - 8), ?_, ?_⟩
    · rw [encodeFrame, List.take_append, frameHead_length, List.take_of_length_le, hh]
      rw [frameHead_length]; omega
    · rw [hb, List.length_take]
      exact ⟨low, h.2, by omega⟩

theorem got_shrinks (bs : Bytes) (events : List Event) (rest : Bytes)
    (h : readFrame bs = .got events rest) : rest.length < bs.length := by
  have := encodeFrame_length events
  have hh : frameHeadLen = 8 := rfl
  rw [(frame_sound _ _ _ h).1, List.length_append]
  omega

theorem scanFuel_enough (n m : Nat) (bs : Bytes) (hn : bs.length < n) (hm : bs.length < m) :
    scanFuel n bs = scanFuel m bs := by
  induction n generalizing m bs with
  | zero => omega
  | succ n ih =>
    cases m with
    | zero => omega
    | succ m =>
      unfold scanFuel
      cases h : readFrame bs with
      | got events rest =>
        have := got_shrinks _ _ _ h
        simp only [ih m rest (by omega) (by omega)]
      | _ => rfl

theorem scan_unfold (bs : Bytes) :
    scan bs =
      match readFrame bs with
      | .eof => ⟨[], 0, .clean⟩
      | .torn => ⟨[], 0, .torn⟩
      | .corrupt damage => ⟨[], 0, .corrupt damage⟩
      | .got events rest =>
        ⟨events :: (scan rest).batches, bs.length - rest.length + (scan rest).validBytes,
          (scan rest).tail⟩ := by
  unfold scan
  rw [scanFuel]
  cases h : readFrame bs with
  | got events rest =>
    have := got_shrinks _ _ _ h
    simp only [scanFuel_enough bs.length (rest.length + 1) rest this (Nat.lt_succ_self _)]
  | _ => rfl

theorem scan_append (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) :
    scan (encodeFrames batches ++ rest) =
      ⟨batches ++ (scan rest).batches, (encodeFrames batches).length + (scan rest).validBytes,
        (scan rest).tail⟩ := by
  induction batches with
  | nil => simp [encodeFrames]
  | cons b bs ih =>
    rw [encodeFrames, List.append_assoc, scan_unfold, frame_roundtrip b (h b (by simp))]
    simp only [ih fun x hx => h x (by simp [hx]), List.cons_append, List.length_append, Recovery.mk.injEq, true_and, and_true]
    omega

theorem scan_empty : scan [] = ⟨[], 0, .clean⟩ := rfl

theorem log_roundtrip (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b) :
    scan (encodeFrames batches) = ⟨batches, (encodeFrames batches).length, .clean⟩ := by
  have := scan_append batches h []
  simpa [scan_empty] using this

theorem encodeFrames_injective (a b : List (List Event)) (ha : ∀ x ∈ a, FrameFits x)
    (hb : ∀ x ∈ b, FrameFits x) (h : encodeFrames a = encodeFrames b) : a = b := by
  have h1 := log_roundtrip a ha
  rw [h, log_roundtrip b hb] at h1
  exact (Recovery.mk.inj h1).1.symm

def tailRead : Tail → FrameRead
  | .clean => .eof
  | .torn => .torn
  | .corrupt damage => .corrupt damage

theorem scan_sound (bs : Bytes) :
    ∃ rest, bs = encodeFrames (scan bs).batches ++ rest ∧
      (scan bs).validBytes = (encodeFrames (scan bs).batches).length ∧
      (∀ b ∈ (scan bs).batches, FrameFits b) ∧ readFrame rest = tailRead (scan bs).tail := by
  rw [scan_unfold]
  cases h : readFrame bs with
  | eof => exact ⟨bs, by simp [encodeFrames, tailRead, h]⟩
  | torn => exact ⟨bs, by simp [encodeFrames, tailRead, h]⟩
  | corrupt d => exact ⟨bs, by simp [encodeFrames, tailRead, h]⟩
  | got events next =>
    have hs := frame_sound _ _ _ h
    have hlt := got_shrinks _ _ _ h
    obtain ⟨rest, h1, h2, h3, h4⟩ := scan_sound next
    refine ⟨rest, ?_, ?_, ?_, h4⟩
    · rw [encodeFrames, List.append_assoc, ← h1]; exact hs.1
    · simp only [encodeFrames, List.length_append, h2]
      have := congrArg List.length hs.1
      rw [List.length_append] at this
      omega
    · intro b hb
      rcases List.mem_cons.mp hb with rfl | hb
      · exact hs.2
      · exact h3 b hb
termination_by bs.length

theorem scan_kept (bs : Bytes) :
    bs.take (scan bs).validBytes = encodeFrames (scan bs).batches := by
  obtain ⟨rest, h1, h2, _⟩ := scan_sound bs
  rw [h2]
  exact (congrArg (List.take _) h1).trans List.take_left

theorem clean_iff_whole (bs : Bytes) :
    (scan bs).tail = .clean ↔ bs = encodeFrames (scan bs).batches := by
  obtain ⟨rest, h1, _, h3, h4⟩ := scan_sound bs
  constructor
  · intro h
    rw [h, tailRead] at h4
    have : rest = [] := by
      by_cases h0 : rest = []
      · exact h0
      · exfalso
        unfold readFrame at h4
        rw [ite_eq_right h0] at h4
        repeat (first | cases h4 | split at h4)
    rw [this, List.append_nil] at h1
    exact h1
  · intro h
    rw [h, log_roundtrip _ h3]

theorem torn_tail_truncated (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (last : List Event) (fits : FrameFits last) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame last).length) :
    openLog (encodeFrames batches ++ (encodeFrame last).take k) =
      .ready batches (encodeFrames batches) := by
  have ht : scan ((encodeFrame last).take k) = ⟨[], 0, .torn⟩ := by
    rw [scan_unfold, cut_frame_torn last fits k some_ cut]
  unfold openLog
  simp only [scan_append batches h, ht, List.append_nil, Nat.add_zero, List.take_left]

theorem incomplete_tail_truncated (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) (some_ : rest ≠ []) (short : Incomplete rest) :
    openLog (encodeFrames batches ++ rest) = .ready batches (encodeFrames batches) := by
  have ht : scan rest = ⟨[], 0, .torn⟩ := by
    rw [scan_unfold, (readFrame_torn_iff rest).mpr ⟨some_, short⟩]
  unfold openLog
  simp only [scan_append batches h, ht, List.append_nil, Nat.add_zero, List.take_left]

theorem clean_log_opens (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b) :
    openLog (encodeFrames batches) = .ready batches (encodeFrames batches) := by
  simp only [openLog, log_roundtrip batches h, List.take_length]

theorem open_idempotent (bs : Bytes) (batches : List (List Event)) (kept : Bytes)
    (h : openLog bs = .ready batches kept) : openLog kept = .ready batches kept := by
  obtain ⟨_, _, _, h3, _⟩ := scan_sound bs
  have : batches = (scan bs).batches ∧ kept = encodeFrames (scan bs).batches := by
    unfold openLog at h
    simp only [scan_kept] at h
    split at h
    · cases h; exact ⟨rfl, rfl⟩
    · cases h; exact ⟨rfl, rfl⟩
    · cases h
  rw [this.1, this.2]
  exact clean_log_opens _ h3

theorem append_after_open (bs : Bytes) (batches : List (List Event)) (kept : Bytes)
    (h : openLog bs = .ready batches kept) (next : List Event) (fits : FrameFits next) :
    openLog (kept ++ encodeFrame next) =
      .ready (batches ++ [next]) (kept ++ encodeFrame next) := by
  obtain ⟨_, _, _, h3, _⟩ := scan_sound bs
  have : batches = (scan bs).batches ∧ kept = encodeFrames (scan bs).batches := by
    unfold openLog at h
    simp only [scan_kept] at h
    split at h
    · cases h; exact ⟨rfl, rfl⟩
    · cases h; exact ⟨rfl, rfl⟩
    · cases h
  have he : kept ++ encodeFrame next = encodeFrames (batches ++ [next]) := by
    rw [encodeFrames_append, this.1, this.2]; simp [encodeFrames]
  rw [he]
  refine clean_log_opens _ fun b hb => ?_
  rcases List.mem_append.mp hb with hb | hb
  · exact h3 b (this.1 ▸ hb)
  · rw [List.mem_singleton.mp hb]; exact fits

theorem every_cut_opens (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (k : Nat) :
    ∃ before after, batches = before ++ after ∧
      openLog ((encodeFrames batches).take k) = .ready before (encodeFrames before) := by
  induction batches generalizing k with
  | nil => exact ⟨[], [], rfl, by simp [encodeFrames, openLog, scan_empty]⟩
  | cons b bs ih =>
    have hb := h b (by simp)
    have hr : ∀ x ∈ bs, FrameFits x := fun x hx => h x (by simp [hx])
    rw [encodeFrames, List.take_append]
    by_cases hk : k < (encodeFrame b).length
    · rw [show k - (encodeFrame b).length = 0 by omega, List.take_zero, List.append_nil]
      refine ⟨[], b :: bs, rfl, ?_⟩
      by_cases h0 : k = 0
      · simp [h0, openLog, scan_empty, encodeFrames]
      · exact torn_tail_truncated [] (by simp) b hb k (by omega) hk
    · obtain ⟨before, after, h1, h2⟩ := ih hr (k - (encodeFrame b).length)
      refine ⟨b :: before, after, by rw [h1]; rfl, ?_⟩
      rw [List.take_of_length_le (by omega)]
      have hs := scan_append [b] (by simpa using hb)
        ((encodeFrames bs).take (k - (encodeFrame b).length))
      simp only [encodeFrames, List.append_nil] at hs
      unfold openLog at h2 ⊢
      rw [hs]
      simp only [scan_kept] at h2
      have fb : ∀ x ∈ before, FrameFits x := fun x hx => hr x (by rw [h1]; simp [hx])
      split at h2
      · rename_i ht
        have := (Opened.ready.inj h2).1
        simp only [ht, Opened.ready.injEq, this, List.cons_append, List.nil_append, true_and]
        rw [List.take_append, List.take_of_length_le (by omega), Nat.add_sub_cancel_left, scan_kept,
          this]; rfl
      · rename_i ht
        have := (Opened.ready.inj h2).1
        simp only [ht, Opened.ready.injEq, this, List.cons_append, List.nil_append, true_and]
        rw [List.take_append, List.take_of_length_le (by omega), Nat.add_sub_cancel_left, scan_kept,
          this]; rfl
      · cases h2

theorem corrupt_frame_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) (damage : Damage) (bad : readFrame rest = .corrupt damage) :
    openLog (encodeFrames batches ++ rest) =
      .halted batches (encodeFrames batches).length damage := by
  have ht : scan rest = ⟨[], 0, .corrupt damage⟩ := by rw [scan_unfold, bad]
  unfold openLog
  simp only [scan_append batches h, ht, List.append_nil, Nat.add_zero]

theorem bad_length_checksum_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (len crc : UInt32) (later : Bytes) (bad : crc ≠ crc32c (encodeU32 len)) :
    openLog (encodeFrames batches ++ (encodeU32 len ++ (encodeU32 crc ++ later))) =
      .halted batches (encodeFrames batches).length .badLengthChecksum :=
  corrupt_frame_halts batches h _ _ (readFrame_bad_length_checksum len crc later bad)

theorem bad_length_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (len : UInt32) (later : Bytes) (bad : len.toNat < 4 ∨ maxFrameLen < len.toNat) :
    openLog (encodeFrames batches ++ (frameHead len ++ later)) =
      .halted batches (encodeFrames batches).length .badLength :=
  corrupt_frame_halts batches h _ _ (readFrame_bad_length len later bad)

theorem bad_checksum_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (body : Bytes) (crc : UInt32) (later : Bytes) (low : 4 ≤ body.length)
    (high : body.length ≤ maxFrameLen) (bad : crc ≠ crc32c body) :
    openLog (encodeFrames batches ++
        (frameHead body.length.toUInt32 ++ (body ++ (encodeU32 crc ++ later)))) =
      .halted batches (encodeFrames batches).length .badChecksum :=
  corrupt_frame_halts batches h _ _ (by rw [readFrame_body body crc later low high, ite_eq_left bad])

theorem bad_body_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (body : Bytes) (later : Bytes) (low : 4 ≤ body.length) (high : body.length ≤ maxFrameLen)
    (bad : decodeFrameBody body = none) :
    openLog (encodeFrames batches ++
        (frameHead body.length.toUInt32 ++ (body ++ (encodeU32 (crc32c body) ++ later)))) =
      .halted batches (encodeFrames batches).length .badBody :=
  corrupt_frame_halts batches h _ _ (by rw [readFrame_body body _ later low high]; simp [bad])

theorem halted_sound (bs : Bytes) (batches : List (List Event)) (offset : Nat) (damage : Damage)
    (h : openLog bs = .halted batches offset damage) :
    ∃ rest, bs = encodeFrames batches ++ rest ∧ offset = (encodeFrames batches).length ∧
      readFrame rest = .corrupt damage := by
  obtain ⟨rest, h1, h2, _, h4⟩ := scan_sound bs
  unfold openLog at h
  dsimp only at h
  split at h
  · cases h
  · cases h
  · rename_i d ht
    simp only [Opened.halted.injEq] at h
    obtain ⟨rfl, rfl, rfl⟩ := h
    exact ⟨rest, h1, h2, by rw [h4, ht]; rfl⟩

theorem ready_sound (bs : Bytes) (batches : List (List Event)) (kept : Bytes)
    (h : openLog bs = .ready batches kept) :
    ∃ rest, bs = kept ++ rest ∧ kept = encodeFrames batches ∧ (rest = [] ∨ Incomplete rest) := by
  have hk := scan_kept bs
  obtain ⟨rest, h1, _, _, h4⟩ := scan_sound bs
  unfold openLog at h
  dsimp only at h
  split at h
  · rename_i ht
    simp only [Opened.ready.injEq] at h
    obtain ⟨rfl, rfl⟩ := h
    exact ⟨[], by rw [hk, List.append_nil]; exact (clean_iff_whole bs).mp ht, hk, .inl rfl⟩
  · rename_i ht
    simp only [Opened.ready.injEq] at h
    obtain ⟨rfl, rfl⟩ := h
    rw [ht, tailRead, readFrame_torn_iff] at h4
    exact ⟨rest, by rw [hk]; exact h1, hk, .inr h4.2⟩
  · cases h

theorem crc32cBit_injective (c d : UInt32) (h : crc32cBit c = crc32cBit d) : c = d := by
  have top (x : UInt32) : (x.toNat / 2).testBit 31 = false :=
    Nat.testBit_lt_two_pow (by have := x.toNat_lt; omega)
  have poly : crc32cPoly.toNat.testBit 31 = true := by decide
  have value (x : UInt32) : (crc32cBit x).toNat =
      if x.toNat % 2 = 1 then x.toNat / 2 ^^^ crc32cPoly.toNat else x.toNat / 2 := by
    have low : (x &&& 1 == 1) = decide (x.toNat % 2 = 1) := by
      rw [Bool.eq_iff_iff, beq_iff_eq, decide_eq_true_iff, ← UInt32.toNat_inj, UInt32.toNat_and]
      exact iff_of_eq (congrArg (· = 1) (Nat.and_one_is_mod _))
    unfold crc32cBit
    rw [low]
    by_cases hx : x.toNat % 2 = 1 <;>
      simp [hx, UInt32.toNat_xor, UInt32.toNat_shiftRight, Nat.shiftRight_eq_div_pow]
  have hv := congrArg UInt32.toNat h
  rw [value, value] at hv
  apply UInt32.toNat_inj.mp
  have bit := congrArg (fun n => n.testBit 31) hv
  by_cases hc : c.toNat % 2 = 1 <;> by_cases hd : d.toNat % 2 = 1
  · simp only [hc, hd, ite_true] at hv
    have := congrArg (· ^^^ crc32cPoly.toNat) hv
    simp only [Nat.xor_assoc, Nat.xor_self, Nat.xor_zero] at this
    omega
  · simp [hc, hd, Nat.testBit_xor, top, poly] at bit
  · simp [hc, hd, Nat.testBit_xor, top, poly] at bit
  · simp only [hc, hd, ite_false] at hv
    omega

theorem crc32cBits_injective (n : Nat) (c d : UInt32) (h : crc32cBits n c = crc32cBits n d) :
    c = d := by
  induction n generalizing c d with
  | zero => exact h
  | succ n ih => exact crc32cBit_injective _ _ (ih _ _ h)

theorem crc32cUpdate_injective (bs : Bytes) (c d : UInt32)
    (h : crc32cUpdate c bs = crc32cUpdate d bs) : c = d := by
  induction bs generalizing c d with
  | nil => exact h
  | cons b rest ih =>
    have := crc32cBits_injective _ _ _ (ih _ _ h)
    exact (UInt32.xor_left_inj _).mp this

theorem crc32cUpdate_append (xs ys : Bytes) (c : UInt32) :
    crc32cUpdate c (xs ++ ys) = crc32cUpdate (crc32cUpdate c xs) ys := by
  induction xs generalizing c with
  | nil => rfl
  | cons x xs ih => exact ih _

theorem crc32c_detects_byte (xs ys : Bytes) (a b : UInt8) (h : a ≠ b) :
    crc32c (xs ++ a :: ys) ≠ crc32c (xs ++ b :: ys) := by
  intro he
  have h1 := (UInt32.xor_left_inj _).mp he
  rw [crc32cUpdate_append, crc32cUpdate_append] at h1
  have h2 := crc32cBits_injective _ _ _ (crc32cUpdate_injective ys _ _ h1)
  have h3 := (UInt32.xor_right_inj _).mp h2
  exact h (UInt8.toUInt32_inj.mp h3)

theorem encodeU32_injective (a b : UInt32) (h : encodeU32 a = encodeU32 b) : a = b := by
  have := congrArg (fun x => decodeU32 (x ++ [])) h
  simpa only [decodeU32_encode, Option.some.injEq, Prod.mk.injEq, and_true] using this

theorem four_bytes (bs : Bytes) (h : bs.length = 4) : ∃ n, bs = encodeU32 n := by
  cases hd : decodeU32 bs with
  | none => have := (decodeU32_none_iff bs).mp hd; omega
  | some p =>
    obtain ⟨n, rest⟩ := p
    have hs := decodeU32_sound _ _ _ hd
    have hl := congrArg List.length hs
    rw [List.length_append, encodeU32_length] at hl
    have : rest = [] := List.eq_nil_of_length_eq_zero (by omega)
    exact ⟨n, by rw [hs, this, List.append_nil]⟩

theorem withCrc_detects_byte (p q xs ys : Bytes) (a b : UInt8) (same : q.length = p.length)
    (whole : withCrc p = xs ++ a :: ys) (changed : a ≠ b) : xs ++ b :: ys ≠ withCrc q := by
  intro he
  unfold withCrc at whole he
  have t1 := congrArg (List.take p.length) whole
  have d1 := congrArg (List.drop p.length) whole
  have t2 := congrArg (List.take p.length) he
  have d2 := congrArg (List.drop p.length) he
  rw [List.take_left] at t1
  rw [List.drop_left] at d1
  rw [List.take_left' same] at t2
  rw [List.drop_left' same] at d2
  by_cases hx : xs.length < p.length
  · obtain ⟨m, hm⟩ : ∃ m, p.length - xs.length = m + 1 := ⟨p.length - xs.length - 1, by omega⟩
    rw [List.take_append, List.take_of_length_le (by omega), hm, List.take_succ_cons] at t1 t2
    rw [List.drop_append, List.drop_of_length_le (by omega), hm, List.drop_succ_cons] at d1 d2
    have hc := encodeU32_injective _ _ (d1.trans d2)
    rw [t1, ← t2] at hc
    exact crc32c_detects_byte _ _ _ _ changed hc
  · rw [List.take_append, show p.length - xs.length = 0 by omega, List.take_zero, List.append_nil]
      at t1 t2
    have hc : p = q := t1.trans t2
    have : xs ++ a :: ys = xs ++ b :: ys := by rw [← whole, he, hc]
    exact changed (List.cons.inj (List.append_cancel_left this)).1

theorem damaged_length_byte_read (len : UInt32) (xs ys : Bytes) (a b : UInt8)
    (head : frameHead len = xs ++ a :: ys) (changed : a ≠ b) (later : Bytes) :
    readFrame (xs ++ b :: ys ++ later) = .corrupt .badLengthChecksum := by
  have hl : (xs ++ b :: ys).length = 8 := by
    have h1 := congrArg List.length head
    rw [frameHead_length] at h1
    simp only [frameHeadLen, List.length_append, List.length_cons] at h1 ⊢
    omega
  obtain ⟨len', h1⟩ := four_bytes ((xs ++ b :: ys).take 4) (by rw [List.length_take]; omega)
  obtain ⟨crc, h2⟩ := four_bytes ((xs ++ b :: ys).drop 4) (by rw [List.length_drop]; omega)
  have hs : xs ++ b :: ys = encodeU32 len' ++ encodeU32 crc := by
    rw [← h1, ← h2, List.take_append_drop]
  have bad : crc ≠ crc32c (encodeU32 len') := by
    rintro rfl
    exact withCrc_detects_byte (encodeU32 len) (encodeU32 len') xs ys a b rfl head changed hs
  rw [hs, List.append_assoc]
  exact readFrame_bad_length_checksum len' crc later bad

theorem damaged_length_byte_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (len : UInt32) (xs ys : Bytes) (a b : UInt8) (head : frameHead len = xs ++ a :: ys)
    (changed : a ≠ b) (later : Bytes) :
    openLog (encodeFrames batches ++ (xs ++ b :: ys ++ later)) =
      .halted batches (encodeFrames batches).length .badLengthChecksum :=
  corrupt_frame_halts batches h _ _ (damaged_length_byte_read len xs ys a b head changed later)

theorem damaged_sealed_body_read (next : List Event) (fits : FrameFits next) (xs ys : Bytes)
    (a b : UInt8) (sealed : withCrc (frameBody next) = xs ++ a :: ys) (changed : a ≠ b)
    (later : Bytes) :
    readFrame (frameHead (frameBody next).length.toUInt32 ++ (xs ++ b :: ys ++ later)) =
      .corrupt .badChecksum := by
  have low : 4 ≤ (frameBody next).length := by rw [frameBody_length]; omega
  have hl : (xs ++ b :: ys).length = (frameBody next).length + 4 := by
    have h1 := congrArg List.length sealed
    rw [withCrc_length] at h1
    simp only [List.length_append, List.length_cons] at h1 ⊢
    omega
  have hb : ((xs ++ b :: ys).take (frameBody next).length).length = (frameBody next).length := by
    rw [List.length_take]; omega
  obtain ⟨crc, h2⟩ := four_bytes ((xs ++ b :: ys).drop (frameBody next).length)
    (by rw [List.length_drop]; omega)
  have hs : xs ++ b :: ys = (xs ++ b :: ys).take (frameBody next).length ++ encodeU32 crc := by
    rw [← h2, List.take_append_drop]
  generalize (xs ++ b :: ys).take (frameBody next).length = body at hb hs
  have bad : crc ≠ crc32c body := by
    rintro rfl
    exact withCrc_detects_byte (frameBody next) body xs ys a b hb sealed changed hs
  rw [hs, List.append_assoc, ← hb, readFrame_body body crc later (hb ▸ low) (hb ▸ fits.2),
    ite_eq_left bad]

theorem damaged_byte_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (next : List Event) (fits : FrameFits next) (xs ys : Bytes) (a b : UInt8)
    (body : frameBody next = xs ++ a :: ys) (changed : a ≠ b) (later : Bytes) :
    openLog (encodeFrames batches ++
        (frameHead (frameBody next).length.toUInt32 ++
          (xs ++ b :: ys ++ encodeU32 (crc32c (frameBody next)) ++ later))) =
      .halted batches (encodeFrames batches).length .badChecksum := by
  have whole : withCrc (frameBody next) =
      xs ++ a :: (ys ++ encodeU32 (crc32c (frameBody next))) := by
    unfold withCrc
    conv => lhs; lhs; rw [body]
    simp
  have := damaged_sealed_body_read next fits xs _ a b whole changed later
  refine corrupt_frame_halts batches h _ _ ?_
  simpa using this

theorem damaged_frame_byte_read (next : List Event) (fits : FrameFits next) (xs ys : Bytes)
    (a b : UInt8) (frame : encodeFrame next = xs ++ a :: ys) (changed : a ≠ b) (later : Bytes) :
    readFrame (xs ++ b :: ys ++ later) =
      .corrupt (if xs.length < frameHeadLen then .badLengthChecksum else .badChecksum) := by
  have hh := frameHead_length (frameBody next).length.toUInt32
  have body (zs : Bytes) (hx : xs = frameHead (frameBody next).length.toUInt32 ++ zs)
      (hz : withCrc (frameBody next) = zs ++ a :: ys) :
      readFrame (xs ++ b :: ys ++ later) =
        .corrupt (if xs.length < frameHeadLen then .badLengthChecksum else .badChecksum) := by
    have hl : ¬ xs.length < frameHeadLen := by rw [hx, List.length_append]; omega
    rw [ite_eq_right hl, hx, List.append_assoc, List.append_assoc, ← List.append_assoc zs]
    exact damaged_sealed_body_read next fits zs ys a b hz changed later
  unfold encodeFrame at frame
  rcases List.append_eq_append_iff.mp frame with ⟨zs, h1, h2⟩ | ⟨zs, h1, h2⟩
  · exact body zs h1 h2
  · cases zs with
    | nil => exact body [] (by simpa using h1.symm) (by simpa using h2.symm)
    | cons z zs =>
      simp only [List.cons_append, List.cons.injEq] at h2
      obtain ⟨rfl, rfl⟩ := h2
      have hl : xs.length < frameHeadLen := by
        rw [← hh, h1, List.length_append, List.length_cons]; omega
      rw [ite_eq_left hl]
      have := damaged_length_byte_read _ xs zs a b h1 changed (withCrc (frameBody next) ++ later)
      simpa using this

theorem damaged_frame_byte_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (next : List Event) (fits : FrameFits next) (xs ys : Bytes) (a b : UInt8)
    (frame : encodeFrame next = xs ++ a :: ys) (changed : a ≠ b) (later : Bytes) :
    openLog (encodeFrames batches ++ (xs ++ b :: ys ++ later)) =
      .halted batches (encodeFrames batches).length
        (if xs.length < frameHeadLen then .badLengthChecksum else .badChecksum) :=
  corrupt_frame_halts batches h _ _
    (damaged_frame_byte_read next fits xs ys a b frame changed later)

theorem maxPayload_value : maxPayload = 16777171 := rfl

theorem single_event_fits (e : Event) (h : e.payload.length ≤ maxPayload) : FrameFits [e] := by
  have h1 : maxPayload = 16777171 := rfl
  have h2 : maxFrameLen = 16777216 := rfl
  have h3 : eventHeadLen = 20 := rfl
  refine ⟨by simp, ?_⟩
  simp only [frameBody_length, encodeEvents, List.length_append, encodeEvent_length, List.length_nil]
  omega

theorem maxPayload_exact (first next : Event) (one : first.payload.length = 1) :
    FrameFits [first, next] ↔ next.payload.length ≤ maxPayload := by
  have h1 : maxPayload = 16777171 := rfl
  have h2 : maxFrameLen = 16777216 := rfl
  have h3 : eventHeadLen = 20 := rfl
  simp only [FrameFits, frameBody_length, encodeEvents, List.length_append, encodeEvent_length,
    List.length_nil, ne_eq, reduceCtorEq, not_false_eq_true, true_and]
  omega

end Frame
