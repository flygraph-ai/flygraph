import Frame
import R4Replay
import R7Header
set_option linter.unusedSimpArgs false

namespace RevisedStore

open Frame
open RevisedLog

structure Disk where
  durable : Bytes
  pending : Bytes
  poisoned : Bool
  deriving DecidableEq, Repr

def Disk.image (d : Disk) : Bytes := d.durable ++ d.pending

def Disk.clean (bs : Bytes) : Disk := ⟨bs, [], false⟩

inductive WriteOut where
  | ok (disk : Disk)
  | refused
  deriving DecidableEq, Repr

def beginWrite (d : Disk) (bytes : Bytes) : WriteOut :=
  if d.poisoned then .refused else .ok ⟨d.durable, d.pending ++ bytes, false⟩

def syncAll (d : Disk) : Disk := ⟨d.durable ++ d.pending, [], d.poisoned⟩

def failWrite (d : Disk) : Disk := ⟨d.durable, d.pending, true⟩

def crash (d : Disk) (k : Nat) : Disk := ⟨d.durable ++ d.pending.take k, [], false⟩

def commit (d : Disk) (bytes : Bytes) : Option Disk :=
  match beginWrite d bytes with
  | .refused => none
  | .ok d' => some (syncAll d')

inductive OpenMode where
  | exclusive
  | shared
  deriving DecidableEq, Repr

inductive Reopen where
  | ready (batches : List (List Event)) (kept : Bytes)
  | torn
  | halted (batches : List (List Event)) (offset : Nat) (damage : Damage)
  | badHeader (err : HeaderError)
  deriving DecidableEq, Repr

def classify (bs : Bytes) : Reopen :=
  match openFile bs with
  | .error e => .badHeader e
  | .ok (.halted batches offset damage) => .halted batches offset damage
  | .ok (.ready batches kept) =>
    if kept = bs then .ready batches kept else .torn

def recoverTorn (bs : Bytes) (mode : OpenMode) : Reopen :=
  match classify bs with
  | .torn =>
    match mode with
    | .exclusive =>
      match openFile bs with
      | .ok (.ready batches kept) => .ready batches kept
      | .ok (.halted batches offset damage) => .halted batches offset damage
      | .error e => .badHeader e
    | .shared => .torn
  | other => other

def reopenDisk (d : Disk) (mode : OpenMode) : Reopen × Disk :=
  match recoverTorn d.image mode, mode with
  | .ready batches kept, .exclusive => (.ready batches kept, Disk.clean kept)
  | result, _ => (result, d)

inductive RwLock where
  | unlocked
  | shared (n : Nat)
  | exclusive
  deriving DecidableEq, Repr

def lockShared : RwLock → Option RwLock
  | .unlocked => some (.shared 1)
  | .shared n => some (.shared (n + 1))
  | .exclusive => none

def lockExclusive : RwLock → Option RwLock
  | .unlocked => some .exclusive
  | .shared _ => none
  | .exclusive => none

def unlockShared : RwLock → RwLock
  | .shared 0 => .unlocked
  | .shared 1 => .unlocked
  | .shared (n + 2) => .shared (n + 1)
  | other => other

def unlockExclusive : RwLock → RwLock
  | .exclusive => .unlocked
  | other => other

def writerHolds : RwLock → Prop
  | .exclusive => True
  | _ => False

def readersHold : RwLock → Prop
  | .shared n => 0 < n
  | _ => False

theorem beginWrite_refused_of_poison (d : Disk) (bytes : Bytes) (hp : d.poisoned = true) :
    beginWrite d bytes = .refused := by
  simp [beginWrite, hp]

theorem commit_clean (bs bytes : Bytes) :
    commit (Disk.clean bs) bytes = some (Disk.clean (bs ++ bytes)) := by
  simp [commit, beginWrite, syncAll, Disk.clean]

theorem synced_survives_crash (d : Disk) (k : Nat) :
    crash (syncAll d) k = Disk.clean (syncAll d).durable := by
  simp [crash, syncAll, Disk.clean]

theorem synced_commit_durable (d : Disk) (bytes : Bytes) (k : Nat) :
    (crash (syncAll ⟨d.durable, d.pending ++ bytes, d.poisoned⟩) k).durable =
      d.durable ++ d.pending ++ bytes := by
  simp [crash, syncAll]

theorem crash_image (d : Disk) (k : Nat) :
    (crash d k).durable = d.durable ++ d.pending.take k ∧ (crash d k).pending = [] := by
  simp [crash]

theorem torn_kept_ne (batches : List (List Event)) (last : List Event) (k : Nat)
    (some_ : 0 < k) (cut : k < (encodeFrame last).length) :
    encodeFile batches ≠ encodeFile batches ++ (encodeFrame last).take k := by
  intro eq
  have ht : ((encodeFrame last).take k).length = k := by
    rw [List.length_take, Nat.min_eq_left (Nat.le_of_lt cut)]
  have hl := congrArg List.length eq
  simp [List.length_append, ht] at hl
  omega

theorem crash_reopen_sound (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (last : List Event) (fits : FrameFits last) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame last).length) :
    let crashed := crash ⟨encodeFile batches, encodeFrame last, false⟩ k
    crashed.durable = encodeFile batches ++ (encodeFrame last).take k ∧
      recoverTorn crashed.durable .exclusive = .ready batches (encodeFile batches) ∧
        (reopenDisk crashed .exclusive).2 = Disk.clean (encodeFile batches) := by
  have himg : (crash ⟨encodeFile batches, encodeFrame last, false⟩ k).durable =
      encodeFile batches ++ (encodeFrame last).take k := by
    simp [crash]
  have hopen : openFile (encodeFile batches ++ (encodeFrame last).take k) =
      .ok (.ready batches (encodeFile batches)) :=
    file_torn_tail_truncated batches h last fits k some_ cut
  have hkept := torn_kept_ne batches last k some_ cut
  have hclass : classify (encodeFile batches ++ (encodeFrame last).take k) = .torn := by
    simp [classify, hopen, hkept]
  have hrec : recoverTorn (encodeFile batches ++ (encodeFrame last).take k) .exclusive =
      .ready batches (encodeFile batches) := by
    simp [recoverTorn, hclass, hopen]
  refine ⟨himg, ?_, ?_⟩
  · simpa [himg] using hrec
  · simp [reopenDisk, Disk.image, himg, hrec, Disk.clean, crash]

theorem recover_crash_idempotent (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (last : List Event) (fits : FrameFits last) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame last).length) (k2 : Nat) :
    recoverTorn
        (crash ((reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false⟩ k) .exclusive).2)
          k2).durable .exclusive =
      recoverTorn
        ((reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false⟩ k) .exclusive).2).durable
        .exclusive ∧
      recoverTorn
        ((reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false⟩ k) .exclusive).2).durable
        .exclusive = .ready batches (encodeFile batches) := by
  have hs := crash_reopen_sound batches h last fits k some_ cut
  have hrec : (reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false⟩ k) .exclusive).2 =
      Disk.clean (encodeFile batches) := hs.2.2
  have hcrash : crash (Disk.clean (encodeFile batches)) k2 = Disk.clean (encodeFile batches) := by
    simp [crash, Disk.clean]
  have hopen := file_roundtrip batches h
  have hclass : classify (encodeFile batches) = .ready batches (encodeFile batches) := by
    simp [classify, hopen]
  have hready : recoverTorn (encodeFile batches) .exclusive =
      .ready batches (encodeFile batches) := by
    simp [recoverTorn, hclass]
  rw [hrec, hcrash]
  simp [Disk.clean, hready]

theorem poison_prevents_midlog_corruption (d : Disk) (bytes : Bytes) :
    beginWrite (failWrite d) bytes = .refused ∧
      (failWrite d).durable = d.durable ∧ (failWrite d).pending = d.pending := by
  simp [beginWrite, failWrite]

theorem midlog_corrupt_untouched (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) (damage : Damage) (bad : readFrame rest = .corrupt damage)
    (mode : OpenMode) :
    let bs := encodeFile batches ++ rest
    recoverTorn bs mode = .halted batches (encodeFile batches).length damage ∧
      (reopenDisk ⟨bs, [], false⟩ mode).2.durable = bs := by
  have hopen := file_corrupt_frame_halts batches h rest damage bad
  have hclass : classify (encodeFile batches ++ rest) =
      .halted batches (encodeFile batches).length damage := by
    simp [classify, hopen]
  have hrec : recoverTorn (encodeFile batches ++ rest) mode =
      .halted batches (encodeFile batches).length damage := by
    simp [recoverTorn, hclass]
  refine ⟨hrec, ?_⟩
  cases mode <;> simp [reopenDisk, Disk.image, hrec]

theorem shared_torn_refuses (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (last : List Event) (fits : FrameFits last) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame last).length) :
    let bs := encodeFile batches ++ (encodeFrame last).take k
    recoverTorn bs .shared = .torn ∧ (reopenDisk ⟨bs, [], false⟩ .shared).2.durable = bs := by
  have hopen := file_torn_tail_truncated batches h last fits k some_ cut
  have hkept := torn_kept_ne batches last k some_ cut
  have hclass : classify (encodeFile batches ++ (encodeFrame last).take k) = .torn := by
    simp [classify, hopen, hkept]
  simp [recoverTorn, hclass, reopenDisk, Disk.image]

theorem rw_lock_mutual_exclusion (l : RwLock) :
    ¬ (writerHolds l ∧ readersHold l) ∧
      (writerHolds l → lockExclusive l = none ∧ lockShared l = none) ∧
        (readersHold l → lockExclusive l = none) := by
  cases l with
  | unlocked => simp [writerHolds, readersHold, lockExclusive, lockShared]
  | shared n =>
    constructor
    · simp [writerHolds, readersHold]
    · constructor
      · intro hw
        cases hw
      · intro _
        simp [lockExclusive]
  | exclusive => simp [writerHolds, readersHold, lockExclusive, lockShared]

theorem shared_reader_read_only (d : Disk) :
    reopenDisk d .shared = (recoverTorn d.image .shared, d) := by
  cases hr : recoverTorn d.image .shared <;> simp [reopenDisk, hr]

theorem committed_prefix_stable (batches more : List (List Event))
    (h : ∀ b ∈ batches ++ more, FrameFits b) :
    openFile (encodeFile (batches ++ more)) =
        .ok (.ready (batches ++ more) (encodeFile (batches ++ more))) ∧
      (encodeFile batches).IsPrefix (encodeFile (batches ++ more)) := by
  refine ⟨file_roundtrip _ h, ⟨encodeFrames more, ?_⟩⟩
  simp [encodeFile, encodeFrames_append, List.append_assoc]

theorem lock_serial_commit (batches : List (List Event)) (next : List Event)
    (h : ∀ b ∈ batches, FrameFits b) (fits : FrameFits next)
    (_held : lockExclusive .unlocked = some .exclusive)
    (_blocked : lockExclusive .exclusive = none) :
    commit (Disk.clean (encodeFile batches)) (encodeFrame next) =
        some (Disk.clean (encodeFile (batches ++ [next]))) ∧
      openFile (encodeFile (batches ++ [next])) =
        .ok (.ready (batches ++ [next]) (encodeFile (batches ++ [next]))) := by
  have hc := commit_clean (encodeFile batches) (encodeFrame next)
  have he : encodeFile batches ++ encodeFrame next = encodeFile (batches ++ [next]) := by
    simp [encodeFile, encodeFrames_append, encodeFrames]
  have hf : ∀ b ∈ batches ++ [next], FrameFits b := by
    intro b hb
    rcases List.mem_append.mp hb with hb | hb
    · exact h b hb
    · rw [List.mem_singleton.mp hb]
      exact fits
  exact ⟨by simpa [he] using hc, file_roundtrip _ hf⟩

theorem multi_writer_linearizable (log more log' : List RevisedAlgebra.LogEvent)
    (s s' : RevisedAlgebra.Store) (now : RevisedAlgebra.Timestamp)
    (op : RevisedAlgebra.Op RevisedAlgebra.KindName)
    (e : RevisedAlgebra.LogEvent) (batches : List (List Event))
    (fits : ∀ b ∈ batches, FrameFits b) (before : RevisedAlgebra.Written log s)
    (clock : tsFits now = true) (range : (RevisedAlgebra.Record.op op).inRange)
    (accepted : RevisedAlgebra.write s now op = .ok (e, s'))
    (appended : RevisedAlgebra.appendExpected (log ++ more) (s.lastId + 1) e = some log')
    (serial : lockExclusive .unlocked = some .exclusive ∧ lockExclusive .exclusive = none) :
    RevisedAlgebra.Written log' s' ∧
      openFile (encodeFile batches) = .ok (.ready batches (encodeFile batches)) ∧
        lockExclusive .exclusive = none := by
  refine ⟨RevisedAlgebra.expected_append_safe log more log' s s' now op e before clock range
      accepted appended, file_roundtrip batches fits, serial.2⟩

end RevisedStore
