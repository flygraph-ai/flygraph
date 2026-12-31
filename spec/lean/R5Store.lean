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
  halted : Bool
  deriving DecidableEq, Repr

def Disk.image (d : Disk) : Bytes := d.durable ++ d.pending

def Disk.clean (bs : Bytes) : Disk := ⟨bs, [], false, false⟩

inductive WriteOut where
  | ok (disk : Disk)
  | refused
  deriving DecidableEq, Repr

def beginWrite (d : Disk) (bytes : Bytes) : WriteOut :=
  if d.poisoned || d.halted then .refused
  else .ok ⟨d.durable, d.pending ++ bytes, false, false⟩

def syncAll (d : Disk) : Disk := ⟨d.durable ++ d.pending, [], d.poisoned, d.halted⟩

def failWrite (d : Disk) : Disk := ⟨d.durable, d.pending, true, d.halted⟩

def crash (d : Disk) (k : Nat) : Disk := ⟨d.durable ++ d.pending.take k, [], false, false⟩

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
  | .halted batches offset damage, _ =>
    (.halted batches offset damage, ⟨d.durable, d.pending, d.poisoned, true⟩)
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

def writerHolds : RwLock → Prop
  | .exclusive => True
  | _ => False

def readersHold : RwLock → Prop
  | .shared n => 0 < n
  | _ => False

structure StoreState where
  lock : RwLock
  disk : Disk
  deriving DecidableEq, Repr

def holdsExclusive (st : StoreState) : Bool :=
  match st.lock with
  | .exclusive => true
  | _ => false

def holdsShared (st : StoreState) : Bool :=
  match st.lock with
  | .shared n => decide (0 < n)
  | _ => false

def lockedBeginWrite (st : StoreState) (bytes : Bytes) : Option StoreState :=
  if holdsExclusive st then
    match beginWrite st.disk bytes with
    | .ok d => some { st with disk := d }
    | .refused => none
  else none

def lockedSyncAll (st : StoreState) : Option StoreState :=
  if holdsExclusive st then some { st with disk := syncAll st.disk } else none

def lockedCommit (st : StoreState) (bytes : Bytes) : Option StoreState :=
  match lockedBeginWrite st bytes with
  | none => none
  | some st' => lockedSyncAll st'

def lockedRecover (st : StoreState) : Reopen × StoreState :=
  if holdsExclusive st then
    let opened := reopenDisk st.disk .exclusive
    (opened.1, { st with disk := opened.2 })
  else if holdsShared st then
    let opened := reopenDisk st.disk .shared
    (opened.1, { st with disk := opened.2 })
  else
    (.torn, st)

theorem beginWrite_refused_of_poison (d : Disk) (bytes : Bytes) (hp : d.poisoned = true) :
    beginWrite d bytes = .refused := by
  simp [beginWrite, hp]

theorem beginWrite_refused_of_halt (d : Disk) (bytes : Bytes) (hh : d.halted = true) :
    beginWrite d bytes = .refused := by
  simp [beginWrite, hh]

theorem commit_clean (bs bytes : Bytes) :
    commit (Disk.clean bs) bytes = some (Disk.clean (bs ++ bytes)) := by
  simp [commit, beginWrite, syncAll, Disk.clean]

theorem synced_survives_crash (d : Disk) (k : Nat) :
    crash (syncAll d) k = Disk.clean (syncAll d).durable := by
  simp [crash, syncAll, Disk.clean]

theorem synced_commit_durable (d : Disk) (bytes : Bytes) (k : Nat) :
    (crash (syncAll ⟨d.durable, d.pending ++ bytes, d.poisoned, d.halted⟩) k).durable =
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
    let crashed := crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k
    crashed.durable = encodeFile batches ++ (encodeFrame last).take k ∧
      recoverTorn crashed.durable .exclusive = .ready batches (encodeFile batches) ∧
        (reopenDisk crashed .exclusive).2 = Disk.clean (encodeFile batches) := by
  have himg : (crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k).durable =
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
        (crash ((reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k)
          .exclusive).2) k2).durable .exclusive =
      recoverTorn
        ((reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k)
          .exclusive).2).durable .exclusive ∧
      recoverTorn
        ((reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k)
          .exclusive).2).durable .exclusive = .ready batches (encodeFile batches) := by
  have hs := crash_reopen_sound batches h last fits k some_ cut
  have hrec :
      (reopenDisk (crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k) .exclusive).2 =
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

theorem poison_prevents_midlog_corruption (batches : List (List Event))
    (h : ∀ b ∈ batches, FrameFits b) (last : List Event) (fits : FrameFits last)
    (k : Nat) (some_ : 0 < k) (cut : k < (encodeFrame last).length) (more : Bytes) :
    let crashed := crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k
    let poisoned := failWrite crashed
    beginWrite poisoned more = .refused ∧
      commit poisoned more = none ∧
        poisoned.durable = crashed.durable ∧
          poisoned.pending = crashed.pending ∧
            recoverTorn poisoned.durable .exclusive = .ready batches (encodeFile batches) ∧
              (reopenDisk poisoned .exclusive).2 = Disk.clean (encodeFile batches) := by
  have hs := crash_reopen_sound batches h last fits k some_ cut
  let crashed := crash ⟨encodeFile batches, encodeFrame last, false, false⟩ k
  have hrefused : beginWrite (failWrite crashed) more = .refused := by
    simp [beginWrite, failWrite]
  have hcommit : commit (failWrite crashed) more = none := by
    simp [commit, hrefused]
  have himg : (failWrite crashed).image = crashed.image := by
    simp [failWrite, Disk.image]
  have hrec : recoverTorn (failWrite crashed).durable .exclusive =
      .ready batches (encodeFile batches) := by
    rw [show (failWrite crashed).durable = crashed.durable from rfl]
    exact hs.2.1
  have hreopen : (reopenDisk (failWrite crashed) .exclusive).2 =
      Disk.clean (encodeFile batches) := by
    have himgcrash : crashed.image = crashed.durable := by
      simp [crashed, crash, Disk.image]
    have hready : recoverTorn crashed.image .exclusive =
        .ready batches (encodeFile batches) := by
      rw [himgcrash]
      exact hs.2.1
    simp [reopenDisk, himg, hready, Disk.clean]
  exact ⟨hrefused, hcommit, rfl, rfl, hrec, hreopen⟩

theorem midlog_corrupt_untouched (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) (damage : Damage) (bad : readFrame rest = .corrupt damage)
    (mode : OpenMode) :
    let bs := encodeFile batches ++ rest
    recoverTorn bs mode = .halted batches (encodeFile batches).length damage ∧
      (reopenDisk ⟨bs, [], false, false⟩ mode).2.durable = bs ∧
        (reopenDisk ⟨bs, [], false, false⟩ mode).2.halted = true := by
  have hopen := file_corrupt_frame_halts batches h rest damage bad
  have hclass : classify (encodeFile batches ++ rest) =
      .halted batches (encodeFile batches).length damage := by
    simp [classify, hopen]
  have hrec : recoverTorn (encodeFile batches ++ rest) mode =
      .halted batches (encodeFile batches).length damage := by
    simp [recoverTorn, hclass]
  refine ⟨hrec, ?_, ?_⟩
  · cases mode <;> simp [reopenDisk, Disk.image, hrec]
  · cases mode <;> simp [reopenDisk, Disk.image, hrec]

theorem halted_refuses_write (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (rest : Bytes) (damage : Damage) (bad : readFrame rest = .corrupt damage)
    (mode : OpenMode) (more : Bytes) :
    (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).1 =
        .halted batches (encodeFile batches).length damage ∧
      (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2.halted = true ∧
        (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2.durable =
          encodeFile batches ++ rest ∧
          (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2.pending = [] ∧
            beginWrite (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2 more =
              .refused ∧
              commit (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2 more =
                none := by
  have hm := midlog_corrupt_untouched batches h rest damage bad mode
  have hhalt : (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2.halted = true :=
    hm.2.2
  have hrefused :
      beginWrite (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2 more =
        .refused :=
    beginWrite_refused_of_halt _ _ hhalt
  have hpend : (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2.pending = [] := by
    cases mode
    · simp [reopenDisk, Disk.image, hm.1]
    · simp [reopenDisk, Disk.image, hm.1]
  have hfst : (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).1 =
      .halted batches (encodeFile batches).length damage := by
    cases mode
    · simp [reopenDisk, Disk.image, hm.1]
    · simp [reopenDisk, Disk.image, hm.1]
  have hcommit : commit (reopenDisk ⟨encodeFile batches ++ rest, [], false, false⟩ mode).2 more =
      none := by
    unfold commit
    rw [hrefused]
  exact ⟨hfst, hhalt, hm.2.1, hpend, hrefused, hcommit⟩

theorem shared_torn_refuses (batches : List (List Event)) (h : ∀ b ∈ batches, FrameFits b)
    (last : List Event) (fits : FrameFits last) (k : Nat) (some_ : 0 < k)
    (cut : k < (encodeFrame last).length) :
    let bs := encodeFile batches ++ (encodeFrame last).take k
    recoverTorn bs .shared = .torn ∧
      (reopenDisk ⟨bs, [], false, false⟩ .shared).2.durable = bs := by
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

theorem write_requires_exclusive (st : StoreState) (bytes : Bytes)
    (h : holdsExclusive st = false) :
    lockedBeginWrite st bytes = none ∧ lockedSyncAll st = none ∧ lockedCommit st bytes = none := by
  simp [lockedBeginWrite, lockedSyncAll, lockedCommit, h]

theorem shared_reader_read_only (st : StoreState) (n : Nat) (bytes : Bytes)
    (held : st.lock = .shared n) (pos : 0 < n) :
    lockedBeginWrite st bytes = none ∧
      lockedSyncAll st = none ∧
        lockedCommit st bytes = none ∧
          (lockedRecover st).2.disk.durable = st.disk.durable ∧
            (lockedRecover st).2.disk.pending = st.disk.pending ∧
              (lockedRecover st).1 = recoverTorn st.disk.image .shared := by
  have hx : holdsExclusive st = false := by simp [holdsExclusive, held]
  have hs : holdsShared st = true := by simp [holdsShared, held, pos]
  have hbytes : (reopenDisk st.disk .shared).2.durable = st.disk.durable ∧
      (reopenDisk st.disk .shared).2.pending = st.disk.pending := by
    cases hr : recoverTorn st.disk.image .shared <;> simp [reopenDisk, hr]
  have hrec1 : (lockedRecover st).1 = recoverTorn st.disk.image .shared := by
    cases hr : recoverTorn st.disk.image .shared <;> simp [lockedRecover, hx, hs, reopenDisk, hr]
  have hdur : (lockedRecover st).2.disk.durable = st.disk.durable := by
    simp [lockedRecover, hx, hs, hbytes]
  have hpend : (lockedRecover st).2.disk.pending = st.disk.pending := by
    simp [lockedRecover, hx, hs, hbytes]
  refine ⟨?_, ?_, ?_, hdur, hpend, hrec1⟩
  · simp [lockedBeginWrite, hx]
  · simp [lockedSyncAll, hx]
  · simp [lockedCommit, lockedBeginWrite, hx]

theorem committed_prefix_stable (batches more : List (List Event))
    (h : ∀ b ∈ batches ++ more, FrameFits b) :
    openFile (encodeFile (batches ++ more)) =
        .ok (.ready (batches ++ more) (encodeFile (batches ++ more))) ∧
      (encodeFile batches).IsPrefix (encodeFile (batches ++ more)) := by
  refine ⟨file_roundtrip _ h, ⟨encodeFrames more, ?_⟩⟩
  simp [encodeFile, encodeFrames_append, List.append_assoc]

theorem lock_serial_commit (st : StoreState) (batches : List (List Event)) (next : List Event)
    (held : st.lock = .exclusive) (hdisk : st.disk = Disk.clean (encodeFile batches))
    (h : ∀ b ∈ batches, FrameFits b) (fits : FrameFits next) :
    lockedCommit st (encodeFrame next) =
        some { lock := .exclusive, disk := Disk.clean (encodeFile (batches ++ [next])) } ∧
      openFile (encodeFile (batches ++ [next])) =
        .ok (.ready (batches ++ [next]) (encodeFile (batches ++ [next]))) ∧
          lockExclusive st.lock = none ∧ lockShared st.lock = none := by
  have hx : holdsExclusive st = true := by simp [holdsExclusive, held]
  have he : encodeFile batches ++ encodeFrame next = encodeFile (batches ++ [next]) := by
    simp [encodeFile, encodeFrames_append, encodeFrames]
  have hf : ∀ b ∈ batches ++ [next], FrameFits b := by
    intro b hb
    rcases List.mem_append.mp hb with hb | hb
    · exact h b hb
    · rw [List.mem_singleton.mp hb]
      exact fits
  have hbegin : lockedBeginWrite st (encodeFrame next) =
      some { lock := .exclusive,
             disk := ⟨encodeFile batches, encodeFrame next, false, false⟩ } := by
    simp [lockedBeginWrite, hx, hdisk, beginWrite, Disk.clean, held]
  have hsync :
      lockedSyncAll
          { lock := .exclusive, disk := ⟨encodeFile batches, encodeFrame next, false, false⟩ } =
        some { lock := .exclusive, disk := Disk.clean (encodeFile batches ++ encodeFrame next) } := by
    simp [lockedSyncAll, holdsExclusive, syncAll, Disk.clean]
  have hcommit : lockedCommit st (encodeFrame next) =
      some { lock := .exclusive, disk := Disk.clean (encodeFile (batches ++ [next])) } := by
    simp [lockedCommit, hbegin, hsync, he]
  exact ⟨hcommit, file_roundtrip _ hf, by simp [held, lockExclusive], by simp [held, lockShared]⟩

theorem multi_writer_linearizable (st : StoreState) (batches : List (List Event))
    (next : List Event) (log more log' : List RevisedAlgebra.LogEvent)
    (s s' : RevisedAlgebra.Store) (now : RevisedAlgebra.Timestamp)
    (op : RevisedAlgebra.Op RevisedAlgebra.KindName) (e : RevisedAlgebra.LogEvent)
    (held : st.lock = .exclusive) (hdisk : st.disk = Disk.clean (encodeFile batches))
    (fits : ∀ b ∈ batches, FrameFits b) (nextFits : FrameFits next)
    (before : RevisedAlgebra.Written log s) (clock : tsFits now = true)
    (range : (RevisedAlgebra.Record.op op).inRange)
    (accepted : RevisedAlgebra.write s now op = .ok (e, s'))
    (appended : RevisedAlgebra.appendExpected (log ++ more) (s.lastId + 1) e = some log') :
    lockedCommit st (encodeFrame next) =
        some { lock := .exclusive, disk := Disk.clean (encodeFile (batches ++ [next])) } ∧
      RevisedAlgebra.Written log' s' ∧
        lockExclusive st.lock = none ∧
          lockShared st.lock = none ∧
            (∀ reader : StoreState,
              reader.lock = .shared 1 →
                reader.disk = Disk.clean (encodeFile (batches ++ [next])) →
                  (lockedRecover reader).2.disk.durable = reader.disk.durable) := by
  have hs := lock_serial_commit st batches next held hdisk fits nextFits
  refine ⟨hs.1, RevisedAlgebra.expected_append_safe log more log' s s' now op e before clock range
      accepted appended, hs.2.2.1, hs.2.2.2, ?_⟩
  intro reader hlock hdisk'
  have := shared_reader_read_only reader 1 [] hlock (by decide)
  simpa [hdisk'] using this.2.2.2.1

inductive LogEntry where
  | absent
  | badPath
  | legacy
  | bytes (bs : Bytes)
  deriving DecidableEq, Repr

structure DirState where
  lock : Bool
  log : LogEntry
  deriving DecidableEq, Repr

inductive Lifecycle where
  | absent
  | lockOnly
  | headerOnly (hasLock : Bool) (torn : Bool)
  | complete (hasLock : Bool) (torn : Bool)
  | halted (offset : Nat) (damage : Damage)
  | badHeader (err : HeaderError)
  | badPath
  | legacy
  deriving DecidableEq, Repr

inductive Repair where
  | truncatedTorn (bytes : Nat)
  | recreatedLock
  | completedGenesis
  deriving DecidableEq, Repr

inductive OpenError where
  | notFound
  | headerOnly
  | lockMissing
  | torn
  | halted (offset : Nat) (damage : Damage)
  | badHeader (err : HeaderError)
  | badPath
  | legacy
  | invalidTimestamp
  deriving DecidableEq, Repr

structure LifecycleOut where
  result : Except OpenError (List (List Event))
  dir : DirState
  created : Bool
  repairs : List Repair
  deriving Repr

def classifyDir (d : DirState) : Lifecycle :=
  match d.log with
  | .badPath => .badPath
  | .legacy => .legacy
  | .absent => if d.lock then .lockOnly else .absent
  | .bytes bs =>
    match openFile bs with
    | .error e => .badHeader e
    | .ok (.halted _ offset damage) => .halted offset damage
    | .ok (.ready [] kept) => .headerOnly d.lock (decide (kept ≠ bs))
    | .ok (.ready (_ :: _) kept) => .complete d.lock (decide (kept ≠ bs))

def openRead (d : DirState) : LifecycleOut :=
  match d.log with
  | .badPath => ⟨.error .badPath, d, false, []⟩
  | .legacy => ⟨.error .legacy, d, false, []⟩
  | .absent => ⟨.error .notFound, d, false, []⟩
  | .bytes bs =>
    if !d.lock then
      ⟨.error .lockMissing, d, false, []⟩
    else
      match openFile bs with
      | .error e => ⟨.error (.badHeader e), d, false, []⟩
      | .ok (.halted _ offset damage) => ⟨.error (.halted offset damage), d, false, []⟩
      | .ok (.ready [] kept) =>
        if kept = bs then ⟨.error .headerOnly, d, false, []⟩
        else ⟨.error .torn, d, false, []⟩
      | .ok (.ready (b :: rest) kept) =>
        if kept = bs then ⟨.ok (b :: rest), d, false, []⟩
        else ⟨.error .torn, d, false, []⟩

def openWrite (d : DirState) : LifecycleOut :=
  match d.log with
  | .badPath => ⟨.error .badPath, d, false, []⟩
  | .legacy => ⟨.error .legacy, d, false, []⟩
  | .absent => ⟨.error .notFound, d, false, []⟩
  | .bytes bs =>
    match openFile bs with
    | .error e => ⟨.error (.badHeader e), d, false, []⟩
    | .ok (.halted _ offset damage) => ⟨.error (.halted offset damage), d, false, []⟩
    | .ok (.ready [] kept) =>
      if kept = bs then ⟨.error .headerOnly, d, false, []⟩
      else ⟨.error .torn, d, false, []⟩
    | .ok (.ready (b :: rest) kept) =>
      let lockRepairs : List Repair := if d.lock then [] else [.recreatedLock]
      let tornRepairs : List Repair :=
        if kept = bs then [] else [.truncatedTorn (bs.length - kept.length)]
      ⟨.ok (b :: rest), ⟨true, .bytes kept⟩, false, lockRepairs ++ tornRepairs⟩

def create (d : DirState) (now : RevisedAlgebra.Timestamp) : LifecycleOut :=
  match d.log with
  | .badPath => ⟨.error .badPath, d, false, []⟩
  | .legacy => ⟨.error .legacy, d, false, []⟩
  | .absent =>
    if tsFits now then
      let g := RevisedAlgebra.firstEvent now
      let bs := encodeFile [[g]]
      ⟨.ok [[g]], ⟨true, .bytes bs⟩, true, []⟩
    else
      ⟨.error .invalidTimestamp, d, false, []⟩
  | .bytes bs =>
    match openFile bs with
    | .ok (.ready [] kept) =>
      if tsFits now then
        let g := RevisedAlgebra.firstEvent now
        let newBs := kept ++ encodeFrame [g]
        let lockRepairs : List Repair := if d.lock then [] else [.recreatedLock]
        let tornRepairs : List Repair :=
          if kept = bs then [] else [.truncatedTorn (bs.length - kept.length)]
        ⟨.ok [[g]], ⟨true, .bytes newBs⟩, true, lockRepairs ++ tornRepairs ++ [.completedGenesis]⟩
      else
        ⟨.error .invalidTimestamp, d, false, []⟩
    | _ => openWrite d

theorem firstEvent_fits (now : RevisedAlgebra.Timestamp) :
    FrameFits [RevisedAlgebra.firstEvent now] := by
  refine ⟨by simp, ?_⟩
  simp [frameBody, encodeEvents, encodeEvent, RevisedAlgebra.firstEvent,
    RevisedAlgebra.encodeRecord, encodeU32_length, encodeU64_length, encodeI64_length,
    maxFrameLen]

theorem scanFuel_nil_validBytes (fuel : Nat) (bs : Bytes)
    (h : (scanFuel fuel bs).batches = []) : (scanFuel fuel bs).validBytes = 0 := by
  cases fuel with
  | zero => simp [scanFuel]
  | succ n =>
    unfold scanFuel at h ⊢
    cases hr : readFrame bs <;> simp [hr] at h ⊢

theorem openLog_ready_nil (bs kept : Bytes) (h : openLog bs = .ready [] kept) : kept = [] := by
  unfold openLog scan at h
  dsimp only at h
  cases ht : (scanFuel (bs.length + 1) bs).tail with
  | clean =>
    rw [ht] at h
    simp only [Opened.ready.injEq] at h
    have hv := scanFuel_nil_validBytes (bs.length + 1) bs h.1
    rw [← h.2, hv]
    simp
  | torn =>
    rw [ht] at h
    simp only [Opened.ready.injEq] at h
    have hv := scanFuel_nil_validBytes (bs.length + 1) bs h.1
    rw [← h.2, hv]
    simp
  | corrupt _ =>
    rw [ht] at h
    simp at h

theorem openFile_ready_nil (bs kept : Bytes) (ho : openFile bs = .ok (.ready [] kept)) :
    kept = encodeHeader logHeader := by
  unfold openFile at ho
  cases hd : decodeHeader bs with
  | error e => rw [hd] at ho; simp at ho
  | ok p =>
    rcases p with ⟨h, rest⟩
    rw [hd] at ho
    by_cases hh : h = logHeader
    · subst hh
      simp only [ne_eq, not_true_eq_false, ↓reduceIte] at ho
      cases hl : openLog rest with
      | ready batches kept' =>
        rw [hl] at ho
        simp only [Except.ok.injEq, Opened.ready.injEq] at ho
        rcases ho with ⟨rfl, rfl⟩
        have hk := openLog_ready_nil rest kept' hl
        simp [hk]
      | halted _ _ _ =>
        rw [hl] at ho
        simp at ho
    · simp [hh] at ho

theorem openRead_never_changes_disk (d : DirState) :
    (openRead d).dir = d ∧ (openRead d).created = false ∧ (openRead d).repairs = [] := by
  rcases d with ⟨lk, lg⟩
  cases lg with
  | absent => simp [openRead]
  | badPath => simp [openRead]
  | legacy => simp [openRead]
  | bytes bs =>
    cases lk with
    | false => simp [openRead]
    | true =>
      unfold openRead
      simp only [Bool.not_true, Bool.false_eq_true, ↓reduceIte]
      cases ho : openFile bs with
      | error e => simp
      | ok res =>
        cases res with
        | halted _ _ _ => simp
        | ready batches kept =>
          cases batches with
          | nil => by_cases h : kept = bs <;> simp [h]
          | cons b rest => by_cases h : kept = bs <;> simp [h]

theorem open_never_creates_absent (lk : Bool) :
    let d : DirState := ⟨lk, .absent⟩
    (openRead d).result = .error .notFound ∧ (openRead d).dir = d ∧ (openRead d).repairs = [] ∧
      (openWrite d).result = .error .notFound ∧ (openWrite d).dir = d ∧ (openWrite d).repairs = [] := by
  cases lk <;> simp [openRead, openWrite]

theorem open_never_creates_headerOnly (lk : Bool) (bs kept : Bytes)
    (ho : openFile bs = .ok (.ready [] kept)) :
    let d : DirState := ⟨lk, .bytes bs⟩
    (∃ e, (openRead d).result = .error e) ∧ (openRead d).dir = d ∧ (openRead d).repairs = [] ∧
      (∃ e, (openWrite d).result = .error e) ∧ (openWrite d).dir = d ∧ (openWrite d).repairs = [] := by
  refine ⟨?_, (openRead_never_changes_disk _).1, (openRead_never_changes_disk _).2.2, ?_, ?_, ?_⟩
  · cases lk with
    | false => exact ⟨.lockMissing, by simp [openRead]⟩
    | true =>
      by_cases h : kept = bs
      · exact ⟨.headerOnly, by simp [openRead, ho, h]⟩
      · exact ⟨.torn, by simp [openRead, ho, h]⟩
  · by_cases h : kept = bs
    · exact ⟨.headerOnly, by simp [openWrite, ho, h]⟩
    · exact ⟨.torn, by simp [openWrite, ho, h]⟩
  · by_cases h : kept = bs <;> simp [openWrite, ho, h]
  · by_cases h : kept = bs <;> simp [openWrite, ho, h]

theorem create_from_absent_or_lockOnly (lk : Bool) (now : RevisedAlgebra.Timestamp)
    (hfit : tsFits now = true) :
    let d : DirState := ⟨lk, .absent⟩
    let out := create d now
    let g := RevisedAlgebra.firstEvent now
    out.result = .ok [[g]] ∧
      out.created = true ∧
      out.repairs = [] ∧
      classifyDir out.dir = .complete true false ∧
      RevisedAlgebra.replay [g] = ⟨some (RevisedAlgebra.genesis now), none⟩ := by
  have hrf : openFile (encodeFile [[RevisedAlgebra.firstEvent now]]) =
      .ok (.ready [[RevisedAlgebra.firstEvent now]] (encodeFile [[RevisedAlgebra.firstEvent now]])) :=
    file_roundtrip [[RevisedAlgebra.firstEvent now]] (by
      intro b hb
      rw [List.mem_singleton.mp hb]
      exact firstEvent_fits now)
  have hrep : RevisedAlgebra.replay [RevisedAlgebra.firstEvent now] =
      ⟨some (RevisedAlgebra.genesis now), none⟩ :=
    RevisedAlgebra.written_replays _ _ (.start now hfit)
  refine ⟨?_, ?_, ?_, ?_, hrep⟩
  · simp [create, hfit]
  · simp [create, hfit]
  · simp [create, hfit]
  · simp [create, hfit, classifyDir, hrf]

theorem create_from_headerOnly (lk : Bool) (bs kept : Bytes) (now : RevisedAlgebra.Timestamp)
    (ho : openFile bs = .ok (.ready [] kept))
    (hfit : tsFits now = true) :
    let d : DirState := ⟨lk, .bytes bs⟩
    let out := create d now
    let g := RevisedAlgebra.firstEvent now
    out.result = .ok [[g]] ∧
      out.created = true ∧
      .completedGenesis ∈ out.repairs ∧
      out.dir = ⟨true, .bytes (encodeFile [[g]])⟩ ∧
      classifyDir out.dir = .complete true false ∧
      RevisedAlgebra.replay [g] = ⟨some (RevisedAlgebra.genesis now), none⟩ := by
  have hkept := openFile_ready_nil bs kept ho
  have heq : kept ++ encodeFrame [RevisedAlgebra.firstEvent now] =
      encodeFile [[RevisedAlgebra.firstEvent now]] := by
    rw [hkept]
    simp [encodeFile, encodeFrames]
  have hrf : openFile (encodeFile [[RevisedAlgebra.firstEvent now]]) =
      .ok (.ready [[RevisedAlgebra.firstEvent now]] (encodeFile [[RevisedAlgebra.firstEvent now]])) :=
    file_roundtrip [[RevisedAlgebra.firstEvent now]] (by
      intro b hb
      rw [List.mem_singleton.mp hb]
      exact firstEvent_fits now)
  have hrep : RevisedAlgebra.replay [RevisedAlgebra.firstEvent now] =
      ⟨some (RevisedAlgebra.genesis now), none⟩ :=
    RevisedAlgebra.written_replays _ _ (.start now hfit)
  refine ⟨?_, ?_, ?_, ?_, ?_, hrep⟩
  · simp [create, ho, hfit]
  · simp [create, ho, hfit]
  · simp [create, ho, hfit]
  · simp [create, ho, hfit, heq]
  · simp [create, ho, hfit, heq, classifyDir, hrf]

theorem create_on_complete_matches_openWrite (d : DirState) (now : RevisedAlgebra.Timestamp)
    (hasLock torn : Bool) (hc : classifyDir d = .complete hasLock torn) :
    create d now = openWrite d ∧ (create d now).created = false := by
  rcases d with ⟨lk, lg⟩
  cases lg with
  | absent => cases lk <;> simp [classifyDir] at hc
  | badPath => simp [classifyDir] at hc
  | legacy => simp [classifyDir] at hc
  | bytes bs =>
    unfold classifyDir at hc
    cases ho : openFile bs with
    | error e => simp [ho] at hc
    | ok res =>
      cases res with
      | halted _ _ _ => simp [ho] at hc
      | ready batches kept =>
        cases batches with
        | nil => simp [ho] at hc
        | cons b rest =>
          simp [create, openWrite, ho]

theorem complete_torn_recovery (lk : Bool) (b : List Event) (rest : List (List Event))
    (h : ∀ x ∈ b :: rest, FrameFits x) (last : List Event) (fits : FrameFits last)
    (k : Nat) (some_ : 0 < k) (cut : k < (encodeFrame last).length)
    (now : RevisedAlgebra.Timestamp) :
    let batches := b :: rest
    let bs := encodeFile batches ++ (encodeFrame last).take k
    let d : DirState := ⟨lk, .bytes bs⟩
    (openWrite d).result = .ok batches ∧
      (openWrite d).dir = ⟨true, .bytes (encodeFile batches)⟩ ∧
      .truncatedTorn k ∈ (openWrite d).repairs ∧
      create d now = openWrite d := by
  have hopen := file_torn_tail_truncated (b :: rest) h last fits k some_ cut
  have hne := torn_kept_ne (b :: rest) last k some_ cut
  refine ⟨?_, ?_, ?_, ?_⟩
  · simp [openWrite, hopen]
  · simp [openWrite, hopen]
  · simp [openWrite, hopen, hne]
    omega
  · simp [create, openWrite, hopen]

theorem openWrite_repairs_empty_iff_unchanged (d : DirState) :
    (openWrite d).repairs = [] ↔ (openWrite d).dir = d := by
  rcases d with ⟨lk, lg⟩
  cases lg with
  | absent => simp [openWrite]
  | badPath => simp [openWrite]
  | legacy => simp [openWrite]
  | bytes bs =>
    unfold openWrite
    cases ho : openFile bs with
    | error e => simp [ho]
    | ok res =>
      cases res with
      | halted _ _ _ => simp [ho]
      | ready batches kept =>
        cases batches with
        | nil => by_cases h : kept = bs <;> simp [ho, h]
        | cons b rest =>
          cases lk <;> by_cases h : kept = bs <;> simp [ho, h]

theorem create_silent_iff_unchanged (d : DirState) (now : RevisedAlgebra.Timestamp) :
    ((create d now).created = false ∧ (create d now).repairs = []) ↔ (create d now).dir = d := by
  rcases d with ⟨lk, lg⟩
  cases lg with
  | badPath => simp [create]
  | legacy => simp [create]
  | absent =>
    by_cases hfit : tsFits now = true
    · simp [create, hfit]
    · simp [create, hfit]
  | bytes bs =>
    unfold create
    cases ho : openFile bs with
    | error e => simp [openWrite, ho]
    | ok res =>
      cases res with
      | halted _ _ _ => simp [openWrite, ho]
      | ready batches kept =>
        cases batches with
        | cons b rest =>
          have h := openWrite_repairs_empty_iff_unchanged ⟨lk, .bytes bs⟩
          simp [openWrite, ho] at h ⊢
        | nil =>
          by_cases hfit : tsFits now = true
          · simp only [ho, hfit, ↓reduceIte, Bool.true_eq_false, false_and, false_iff]
            intro heq
            have hbs : kept ++ encodeFrame [RevisedAlgebra.firstEvent now] = bs := by
              injection heq with _ hlog
              injection hlog
            have hkept_hdr := openFile_ready_nil bs kept ho
            have hrf := file_roundtrip [[RevisedAlgebra.firstEvent now]] (by
              intro b hb
              rw [List.mem_singleton.mp hb]
              exact firstEvent_fits now)
            have hfile : encodeFile [[RevisedAlgebra.firstEvent now]] =
                encodeHeader logHeader ++ encodeFrame [RevisedAlgebra.firstEvent now] := by
              simp [encodeFile, encodeFrames]
            rw [hkept_hdr, ← hfile] at hbs
            rw [← hbs] at ho
            rw [hrf] at ho
            simp at ho
          · simp [ho, hfit]


def sliceBytes (bs : Bytes) (offset len : Nat) : Bytes :=
  (bs.drop offset).take len

theorem sliceBytes_append_left (p tail : Bytes) (o n : Nat) (h : o + n ≤ p.length) :
    sliceBytes (p ++ tail) o n = sliceBytes p o n := by
  unfold sliceBytes
  have ho : o ≤ p.length := by omega
  rw [List.drop_append_of_le_length ho]
  have hn : n ≤ (p.drop o).length := by
    rw [List.length_drop]
    omega
  rw [List.take_append_of_le_length hn]

theorem sliceBytes_of_isPrefix (p log : Bytes) (o n : Nat)
    (hp : p.IsPrefix log) (h : o + n ≤ p.length) :
    sliceBytes log o n = sliceBytes p o n := by
  rcases hp with ⟨tail, rfl⟩
  exact sliceBytes_append_left p tail o n h

theorem sliceBytes_exact (pre target post : Bytes) :
    sliceBytes (pre ++ target ++ post) pre.length target.length = target := by
  unfold sliceBytes
  rw [List.append_assoc, List.drop_left, List.take_left]

theorem readFrame_at_offset_of_prefix (p log : Bytes) (o n : Nat) (events : List Event)
    (hp : p.IsPrefix log) (hbound : o + n ≤ p.length)
    (hframe : sliceBytes p o n = encodeFrame events) (hfits : FrameFits events) :
    readFrame (sliceBytes log o n) = .got events [] := by
  rw [sliceBytes_of_isPrefix p log o n hp hbound, hframe]
  simpa using frame_roundtrip events hfits []

theorem readFrame_at_offset_of_decoded (p log : Bytes) (o n : Nat) (events : List Event)
    (hp : p.IsPrefix log) (hbound : o + n ≤ p.length)
    (hread : readFrame (sliceBytes p o n) = .got events []) :
    readFrame (sliceBytes log o n) = .got events [] := by
  have ⟨hframe, hfits⟩ := frame_sound (sliceBytes p o n) events [] hread
  rw [List.append_nil] at hframe
  exact readFrame_at_offset_of_prefix p log o n events hp hbound hframe hfits

theorem readFrame_at_offset_committed (before after more : List (List Event)) (events : List Event)
    (h : ∀ b ∈ (before ++ [events] ++ after) ++ more, FrameFits b) :
    let p := encodeFile (before ++ [events] ++ after)
    let o := (encodeFile before).length
    let n := (encodeFrame events).length
    o + n ≤ p.length ∧
      p.IsPrefix (encodeFile ((before ++ [events] ++ after) ++ more)) ∧
      readFrame (sliceBytes (encodeFile ((before ++ [events] ++ after) ++ more)) o n) =
        .got events [] := by
  intro p o n
  have hsplit : p = encodeFile before ++ encodeFrame events ++ encodeFrames after := by
    simp [p, encodeFile, encodeFrames_append, encodeFrames, List.append_assoc]
  have hbound : o + n ≤ p.length := by
    rw [hsplit]
    simp [o, n]
  have hpref : p.IsPrefix (encodeFile ((before ++ [events] ++ after) ++ more)) :=
    (committed_prefix_stable (before ++ [events] ++ after) more h).2
  have hslice : sliceBytes p o n = encodeFrame events := by
    rw [hsplit]
    exact sliceBytes_exact (encodeFile before) (encodeFrame events) (encodeFrames after)
  have hfits : FrameFits events := by
    apply h events
    simp
  exact ⟨hbound, hpref,
    readFrame_at_offset_of_prefix p (encodeFile ((before ++ [events] ++ after) ++ more))
      o n events hpref hbound hslice hfits⟩

theorem decodeEvent_at_offset_of_prefix (p log : Bytes) (o n : Nat) (e : Event)
    (hp : p.IsPrefix log) (hbound : o + n ≤ p.length)
    (hev : sliceBytes p o n = encodeEvent e) (hlen : e.payload.length < 4294967296) :
    decodeEvent (sliceBytes log o n) = some (e, []) := by
  rw [sliceBytes_of_isPrefix p log o n hp hbound, hev]
  simpa using decodeEvent_encode e hlen []

theorem payload_at_offset_of_prefix (p log : Bytes) (o n : Nat) (payload : Bytes)
    (hp : p.IsPrefix log) (hbound : o + n ≤ p.length)
    (hpay : sliceBytes p o n = payload) :
    sliceBytes log o n = payload := by
  rw [sliceBytes_of_isPrefix p log o n hp hbound, hpay]

end RevisedStore
