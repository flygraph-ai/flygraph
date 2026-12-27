import Frame
set_option linter.unusedSimpArgs false
set_option maxRecDepth 100000

namespace RevisedLog

open Frame

def FORMAT_VERSION : UInt32 := 2

def headerLen : Nat := 32

def magicBytes : Bytes := [0x46, 0x4C, 0x59, 0x47, 0x52, 0x41, 0x50, 0x48]

def legacyMagicBytes : Bytes := [0x46, 0x4C, 0x59, 0x47, 0x5F, 0x4C, 0x4F, 0x47]

structure Header where
  firstSeq : UInt64
  deriving DecidableEq, Repr

inductive HeaderError where
  | corruptHeader
  | badVersion
  deriving DecidableEq, Repr

def headerPrefixV (version : UInt32) (firstSeq : UInt64) : Bytes :=
  magicBytes ++ encodeU32 version ++ encodeU32 0 ++ encodeU64 firstSeq ++ encodeU32 0

def encodeHeaderV (version : UInt32) (h : Header) : Bytes :=
  let pre := headerPrefixV version h.firstSeq
  pre ++ encodeU32 (crc32c pre)

def headerVersion (bs : Bytes) : Option UInt32 := (decodeU32 (bs.drop 8)).map Prod.fst

def decodeHeaderV (version : UInt32) (bs : Bytes) : Except HeaderError (Header × Bytes) :=
  if bs.length < headerLen then .error .corruptHeader
  else if bs.take 8 ≠ magicBytes then .error .corruptHeader
  else if headerVersion bs ≠ some version then .error .badVersion
  else
    match decodeU64 (bs.drop 16) with
    | none => .error .corruptHeader
    | some (firstSeq, _) =>
      if firstSeq = 0 ∨ bs.take headerLen ≠ encodeHeaderV version ⟨firstSeq⟩ then
        .error .corruptHeader
      else .ok (⟨firstSeq⟩, bs.drop headerLen)

def encodeHeader (h : Header) : Bytes := encodeHeaderV FORMAT_VERSION h

def decodeHeader (bs : Bytes) : Except HeaderError (Header × Bytes) :=
  decodeHeaderV FORMAT_VERSION bs

theorem encodeHeaderV_length (v : UInt32) (h : Header) : (encodeHeaderV v h).length = 32 := by
  simp [encodeHeaderV, headerPrefixV, magicBytes, encodeU32_length, encodeU64_length]

theorem encodeHeaderV_take8 (v : UInt32) (h : Header) (rest : Bytes) :
    (encodeHeaderV v h ++ rest).take 8 = magicBytes := by
  simp [encodeHeaderV, headerPrefixV, magicBytes, encodeU32, encodeU64, List.take]

theorem encodeHeaderV_drop8 (v : UInt32) (h : Header) (rest : Bytes) :
    (encodeHeaderV v h ++ rest).drop 8 =
      encodeU32 v ++ (encodeU32 0 ++ encodeU64 h.firstSeq ++ encodeU32 0 ++
        encodeU32 (crc32c (headerPrefixV v h.firstSeq)) ++ rest) := by
  simp [encodeHeaderV, headerPrefixV, magicBytes, List.append_assoc]

theorem encodeHeaderV_drop16 (v : UInt32) (h : Header) (rest : Bytes) :
    (encodeHeaderV v h ++ rest).drop 16 =
      encodeU64 h.firstSeq ++ (encodeU32 0 ++
        encodeU32 (crc32c (headerPrefixV v h.firstSeq)) ++ rest) := by
  have : (encodeHeaderV v h ++ rest).drop 16 = ((encodeHeaderV v h ++ rest).drop 8).drop 8 := by
    rw [List.drop_drop]
  rw [this, encodeHeaderV_drop8]
  simp [encodeU32, List.append_assoc]

theorem headerVersion_encode (v : UInt32) (h : Header) (rest : Bytes) :
    headerVersion (encodeHeaderV v h ++ rest) = some v := by
  simp only [headerVersion, encodeHeaderV_drop8, decodeU32_encode, Option.map_some]

theorem header_roundtripV (v : UInt32) (h : Header) (hne : h.firstSeq ≠ 0) (rest : Bytes) :
    decodeHeaderV v (encodeHeaderV v h ++ rest) = .ok (h, rest) := by
  have hl : ¬ (encodeHeaderV v h ++ rest).length < headerLen := by
    simp [encodeHeaderV_length, headerLen]
  have ht : (encodeHeaderV v h ++ rest).take headerLen = encodeHeaderV v h := by
    simp [headerLen, encodeHeaderV_length, List.take_left]
  have hd : (encodeHeaderV v h ++ rest).drop headerLen = rest := by
    simp [headerLen, encodeHeaderV_length, List.drop_left]
  unfold decodeHeaderV
  rw [ite_eq_right hl]
  simp [encodeHeaderV_take8, headerVersion_encode, encodeHeaderV_drop16, decodeU64_encode, ht, hd,
    hne]

theorem wrong_version_refused (v w : UInt32) (h : Header) (rest : Bytes) (hne : v ≠ w) :
    decodeHeaderV v (encodeHeaderV w h ++ rest) = .error .badVersion := by
  have hl : ¬ (encodeHeaderV w h ++ rest).length < headerLen := by
    simp [encodeHeaderV_length, headerLen]
  have : ¬ w = v := fun e => hne e.symm
  unfold decodeHeaderV
  rw [ite_eq_right hl]
  simp [encodeHeaderV_take8, headerVersion_encode, this]

theorem header_soundV (v : UInt32) (bs rest : Bytes) (h : Header)
    (ok : decodeHeaderV v bs = .ok (h, rest)) : bs = encodeHeaderV v h ++ rest := by
  unfold decodeHeaderV at ok
  split at ok; · cases ok
  split at ok; · cases ok
  split at ok; · cases ok
  split at ok; · cases ok
  split at ok
  · cases ok
  · rename_i hc
    have hc := (not_or.mp hc).2
    simp only [Except.ok.injEq, Prod.mk.injEq] at ok
    obtain ⟨rfl, rfl⟩ := ok
    rw [← Classical.not_not.mp hc, List.take_append_drop]

theorem format_version_is_two : FORMAT_VERSION = 2 := rfl

theorem header_roundtrip (h : Header) (hne : h.firstSeq ≠ 0) (rest : Bytes) :
    decodeHeader (encodeHeader h ++ rest) = .ok (h, rest) :=
  header_roundtripV FORMAT_VERSION h hne rest

theorem header_sound (bs rest : Bytes) (h : Header) (ok : decodeHeader bs = .ok (h, rest)) :
    bs = encodeHeader h ++ rest :=
  header_soundV FORMAT_VERSION bs rest h ok

theorem other_version_refused (v : UInt32) (h : Header) (rest : Bytes) (hne : v ≠ 2) :
    decodeHeader (encodeHeaderV v h ++ rest) = .error .badVersion :=
  wrong_version_refused FORMAT_VERSION v h rest fun e => hne e.symm

theorem short_header_refused (bs : Bytes) (h : bs.length < headerLen) :
    decodeHeader bs = .error .corruptHeader := by
  simp [decodeHeader, decodeHeaderV, h]

theorem wrong_magic_refused (bs : Bytes) (h : bs.take 8 ≠ magicBytes) :
    decodeHeader bs = .error .corruptHeader := by
  unfold decodeHeader decodeHeaderV
  split
  · rfl
  · simp [h]

theorem headerPrefixV_length (v : UInt32) (n : UInt64) : (headerPrefixV v n).length = 28 := by
  simp [headerPrefixV, magicBytes, encodeU32_length, encodeU64_length]

theorem legacy_magic_differs : legacyMagicBytes ≠ magicBytes := by decide

theorem legacy_magic_refused (rest : Bytes) :
    decodeHeader (legacyMagicBytes ++ rest) = .error .corruptHeader :=
  wrong_magic_refused _ (by
    rw [List.take_left' (show legacyMagicBytes.length = 8 from rfl)]
    exact legacy_magic_differs)

def encodeLegacyHeader (version : UInt32) (h : Header) : Bytes :=
  withCrc (legacyMagicBytes ++ encodeU32 version ++ encodeU32 0 ++ encodeU64 h.firstSeq ++
    encodeU32 0)

theorem legacy_header_refused (version : UInt32) (h : Header) (rest : Bytes) :
    decodeHeader (encodeLegacyHeader version h ++ rest) = .error .corruptHeader := by
  unfold encodeLegacyHeader withCrc
  simp only [List.append_assoc]
  exact legacy_magic_refused _

theorem encodeHeader_sealed (h : Header) :
    encodeHeader h = withCrc (headerPrefixV FORMAT_VERSION h.firstSeq) := rfl

theorem damaged_header_byte_refused (h : Header) (xs ys : Bytes) (a b : UInt8)
    (header : encodeHeader h = xs ++ a :: ys) (changed : a ≠ b) (rest : Bytes) :
    ∃ e, decodeHeader (xs ++ b :: ys ++ rest) = .error e := by
  cases hd : decodeHeader (xs ++ b :: ys ++ rest) with
  | error e => exact ⟨e, rfl⟩
  | ok p =>
    exfalso
    obtain ⟨h', rest'⟩ := p
    have hs := header_sound _ _ _ hd
    have hl : (xs ++ b :: ys).length = (encodeHeader h').length := by
      have h1 := congrArg List.length header
      have h2 := encodeHeaderV_length FORMAT_VERSION h
      have h3 := encodeHeaderV_length FORMAT_VERSION h'
      simp only [encodeHeader, List.length_append, List.length_cons] at h1 h2 h3 ⊢
      omega
    have he : xs ++ b :: ys = encodeHeader h' := (List.append_inj hs hl).1
    exact withCrc_detects_byte _ _ xs ys a b
      (by rw [headerPrefixV_length, headerPrefixV_length]) header changed he

def logHeader : Header := ⟨1⟩

def v1HeaderBytes : Bytes :=
  [0x46, 0x4C, 0x59, 0x47, 0x52, 0x41, 0x50, 0x48, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
   0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xF0, 0x80, 0x42, 0xED]

def v2HeaderBytes : Bytes :=
  [0x46, 0x4C, 0x59, 0x47, 0x52, 0x41, 0x50, 0x48, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
   0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x37, 0x98, 0x86, 0xB4]

theorem v1_header_golden : encodeHeaderV 1 logHeader = v1HeaderBytes := by decide

theorem v2_header_golden : encodeHeader logHeader = v2HeaderBytes := by decide

theorem v1_header_rejected_by_v2 :
    decodeHeader v1HeaderBytes = .error .badVersion := by
  rw [← v1_header_golden]
  exact other_version_refused 1 logHeader [] (by decide)

theorem v2_header_rejected_by_v1 :
    decodeHeaderV 1 v2HeaderBytes = .error .badVersion := by
  rw [← v2_header_golden]
  exact wrong_version_refused 1 FORMAT_VERSION logHeader [] (by decide)

def openFile (bs : Bytes) : Except HeaderError Opened :=
  match decodeHeader bs with
  | .error e => .error e
  | .ok (h, rest) =>
    if h ≠ logHeader then .error .corruptHeader
    else
      match openLog rest with
      | .ready batches kept => .ok (.ready batches (encodeHeader h ++ kept))
      | .halted batches offset damage => .ok (.halted batches (headerLen + offset) damage)

def encodeFile (batches : List (List Event)) : Bytes :=
  encodeHeader logHeader ++ encodeFrames batches

theorem file_roundtrip (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b) :
    openFile (encodeFile batches) = .ok (.ready batches (encodeFile batches)) := by
  unfold openFile encodeFile
  rw [header_roundtrip logHeader (by decide)]
  simp only [ne_eq, not_true_eq_false, ite_false, clean_log_opens batches h]

theorem file_torn_tail_truncated (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (last : List Event) (fits : FrameFits last) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame last).length) :
    openFile (encodeFile batches ++ (encodeFrame last).take k) =
      .ok (.ready batches (encodeFile batches)) := by
  unfold openFile encodeFile
  rw [List.append_assoc, header_roundtrip logHeader (by decide)]
  simp only [ne_eq, not_true_eq_false, ite_false,
    torn_tail_truncated batches h last fits k some_ cut]

theorem file_corrupt_frame_halts (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) (damage : Damage) (bad : readFrame rest = .corrupt damage) :
    openFile (encodeFile batches ++ rest) =
      .ok (.halted batches (encodeFile batches).length damage) := by
  unfold openFile encodeFile
  rw [List.append_assoc, header_roundtrip logHeader (by decide)]
  simp only [ne_eq, not_true_eq_false, ite_false, corrupt_frame_halts batches h rest damage bad,
    List.length_append, encodeHeader, encodeHeaderV_length, headerLen]

theorem legacy_file_refused (rest : Bytes) :
    openFile (legacyMagicBytes ++ rest) = .error .corruptHeader := by
  unfold openFile
  rw [legacy_magic_refused]

theorem file_damaged_length_byte_halts (batches : List (List Event))
    (h : ∀ b ∈ batches, FrameFits b) (len : UInt32) (xs ys : Bytes) (a b : UInt8)
    (head : frameHead len = xs ++ a :: ys) (changed : a ≠ b) (later : Bytes) :
    openFile (encodeFile batches ++ (xs ++ b :: ys ++ later)) =
      .ok (.halted batches (encodeFile batches).length .badLengthChecksum) :=
  file_corrupt_frame_halts batches h _ _
    (damaged_length_byte_read len xs ys a b head changed later)

theorem file_damaged_frame_byte_halts (batches : List (List Event))
    (h : ∀ b ∈ batches, FrameFits b) (next : List Event) (fits : FrameFits next)
    (xs ys : Bytes) (a b : UInt8) (frame : encodeFrame next = xs ++ a :: ys) (changed : a ≠ b)
    (later : Bytes) :
    openFile (encodeFile batches ++ (xs ++ b :: ys ++ later)) =
      .ok (.halted batches (encodeFile batches).length
        (if xs.length < frameHeadLen then .badLengthChecksum else .badChecksum)) :=
  file_corrupt_frame_halts batches h _ _
    (damaged_frame_byte_read next fits xs ys a b frame changed later)

theorem file_every_cut_opens (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (k : Nat) (header : headerLen ≤ k) :
    ∃ before after, batches = before ++ after ∧
      openFile ((encodeFile batches).take k) = .ok (.ready before (encodeFile before)) := by
  obtain ⟨before, after, h1, h2⟩ := every_cut_opens batches h (k - headerLen)
  have hl : (encodeHeader logHeader).length = headerLen := encodeHeaderV_length _ _
  refine ⟨before, after, h1, ?_⟩
  unfold openFile encodeFile
  rw [List.take_append, List.take_of_length_le (by omega), hl, header_roundtrip logHeader (by decide)]
  simp only [ne_eq, not_true_eq_false, ite_false, h2]

end RevisedLog
