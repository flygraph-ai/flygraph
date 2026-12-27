import R4Replay
set_option linter.unusedSimpArgs false

namespace RevisedAlgebra

def asOf (s : Store) (atId : EventId) : Store :=
  { events := s.events.filter fun e => decide (e.id.toNat ≤ atId.toNat)
    kinds := s.kinds.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    nodes := s.nodes.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    nodeKinds := s.nodeKinds.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    edges := s.edges.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    claims := s.claims.filter fun r => decide (r.eventId.toNat ≤ atId.toNat) }

structure NodeView where
  node : NodeId
  key : Option String
  kinds : List (KindName × Option String)
  deriving DecidableEq, Repr

structure EdgeView where
  edge : EdgeId
  src : NodeId
  dst : NodeId
  kind : KindName
  deriving DecidableEq, Repr

def kindsOf (s : Store) : List KindName := activeKinds s

def unknownKinds (s : Store) (names : List KindName) : List KindName :=
  (names.filter fun k => !kindKnown s.kinds k).eraseDups.mergeSort (· ≤ ·)

def nodeBirthKey (s : Store) (n : NodeId) : Option String :=
  match s.nodes.find? fun r => r.node == n && match r.action with | .create _ => true | .retire => false with
  | some r => r.action.key
  | none => none

def kindPairLe (a b : KindName × Option String) : Bool := a.1 ≤ b.1

def currentNodeKinds (s : Store) (n : NodeId) : List (KindName × Option String) :=
  ((s.nodeKinds.filter fun r => r.node == n).foldl
      (fun acc r =>
        if acc.any fun p => p.1 == r.kind then acc
        else
          match r.action with
          | .set v => (r.kind, v) :: acc
          | .unset => acc)
      []).mergeSort kindPairLe

def nodeView (s : Store) (n : NodeId) : Option NodeView :=
  if s.nodeLive n then some ⟨n, nodeBirthKey s n, currentNodeKinds s n⟩ else none

def nodeByKey (s : Store) (key : String) : Option NodeView :=
  match s.nodes.find? fun r => r.action == .create (some key) with
  | some r => if s.nodeLive r.node then nodeView s r.node else none
  | none => none

def activeNodes (s : Store) : List NodeView :=
  (s.nodes.filter fun r => r.eventId == r.node).reverse.filterMap fun r => nodeView s r.node

def nodeLive (s : Store) (n : NodeId) : Bool := s.nodeLive n

def edgeView (s : Store) (e : EdgeId) : Option EdgeView :=
  match s.edges.find? fun r => r.edge == e with
  | some r =>
    match r.entry with
    | .linked k =>
      if nodeLive s r.src && nodeLive s r.dst && !s.edgeRetired e then some ⟨e, r.src, r.dst, k⟩
      else none
    | .retired => none
  | none => none

def activeEdges (s : Store) : List EdgeView :=
  (s.edges.filter fun r => r.eventId == r.edge).reverse.filterMap fun r => edgeView s r.edge

def activeClaims (s : Store) (ts : Timestamp) : List ClaimRow :=
  (s.claims.filter fun r =>
    r.status == .leased && !s.claimRetired r.claim && decide (ts < r.expiresAt)).reverse

def hasAll (view : NodeView) (allOf : List KindName) : Bool :=
  allOf.all fun k => view.kinds.any fun p => p.1 == k

def hasAny (view : NodeView) (anyOf : List KindName) : Bool :=
  anyOf.isEmpty || anyOf.any fun k => view.kinds.any fun p => p.1 == k

def hasNone (view : NodeView) (noneOf : List KindName) : Bool :=
  noneOf.all fun k => !(view.kinds.any fun p => p.1 == k)

def matchesValue (view : NodeView) (valueKind : Option KindName) (value : Option String) : Bool :=
  match value with
  | none => true
  | some v =>
    match valueKind with
    | none => view.kinds.any fun p => p.2 == some v
    | some k => view.kinds.any fun p => p.1 == k && p.2 == some v

def nodesFiltered (s : Store) (allOf anyOf noneOf : List KindName)
    (valueKind : Option KindName) (value : Option String) : List NodeView :=
  (activeNodes s).filter fun view =>
    hasAll view allOf && hasAny view anyOf && hasNone view noneOf &&
      matchesValue view valueKind value

def ready (s : Store) (ts : Timestamp) : List NodeView :=
  (activeNodes s).filter fun view => !s.nodeHeld view.node ts

def blockedBy (s : Store) (n : NodeId) (dependsOn doneKinds : List KindName) : Bool :=
  (activeEdges s).any fun e =>
    e.src == n && (dependsOn.isEmpty || dependsOn.contains e.kind) &&
      nodeLive s e.dst && !(doneKinds.any fun k => s.nodeHasKind e.dst k)

def readyFiltered (s : Store) (ts : Timestamp) (dependsOn doneKinds allOf anyOf noneOf : List KindName) :
    List NodeView :=
  (ready s ts).filter fun view =>
    hasAll view allOf && hasAny view anyOf && hasNone view noneOf &&
      !blockedBy s view.node dependsOn doneKinds

def unclaimedFiltered (s : Store) (ts : Timestamp) (allOf anyOf noneOf : List KindName) :
    List NodeView :=
  (ready s ts).filter fun view => hasAll view allOf && hasAny view anyOf && hasNone view noneOf

def edgesFiltered (s : Store) (kind : Option KindName) (src dst : Option NodeId) : List EdgeView :=
  (activeEdges s).filter fun e =>
    (match kind with | none => true | some k => e.kind == k) &&
      (match src with | none => true | some n => e.src == n) &&
        (match dst with | none => true | some n => e.dst == n)

def claimsFiltered (s : Store) (ts : Timestamp) (node : Option NodeId) : List ClaimRow :=
  (activeClaims s ts).filter fun r => match node with | none => true | some n => r.node == n

inductive EntityType where
  | genesis
  | vocab
  | retiredVocab
  | node
  | retiredNode
  | edge
  | retiredEdge
  | claim
  | retiredClaim
  | event
  | unknown
  deriving DecidableEq, Repr

def entityType (s : Store) (id : EventId) : EntityType :=
  if !(s.events.any fun e => e.id == id) then .unknown
  else if id == 1 then .genesis
  else if let some r := s.kinds.find? fun r => r.eventId == id then
    if r.action == .add then
      if kindRetired s.kinds r.kind then .retiredVocab else .vocab
    else .event
  else if s.nodes.any fun r => r.node == id then
    if s.nodeRetired id then .retiredNode else .node
  else if s.edges.any fun r => r.edge == id then
    if s.edgeRetired id then .retiredEdge else .edge
  else if s.claims.any fun r => r.claim == id then
    if s.claimRetired id then .retiredClaim else .claim
  else .event

structure Observation where
  kinds : List KindName
  nodes : List NodeView
  edges : List EdgeView
  claims : List ClaimRow
  deriving DecidableEq, Repr

def observe (s : Store) (ts : Timestamp) : Observation :=
  ⟨kindsOf s, activeNodes s, activeEdges s, activeClaims s ts⟩

def EdgeLive (s : Store) (e : EdgeId) : Prop := EdgeListed s e ∧ ¬ EdgeGone s e

structure RowsSorted (s : Store) : Prop where
  nodes : s.nodes.Pairwise fun newer older => older.eventId.toNat < newer.eventId.toNat
  nodeKinds : s.nodeKinds.Pairwise fun newer older => older.eventId.toNat < newer.eventId.toNat
  edges : s.edges.Pairwise fun newer older => older.eventId.toNat < newer.eventId.toNat
  claims : s.claims.Pairwise fun newer older => older.eventId.toNat ≤ newer.eventId.toNat

theorem asOf_asOf (s : Store) (a b : EventId) (h : a.toNat ≤ b.toNat) :
    asOf (asOf s b) a = asOf s a ∧ asOf (asOf s a) b = asOf s a := by
  have down (n : Nat) : (decide (n ≤ a.toNat) && decide (n ≤ b.toNat)) = decide (n ≤ a.toNat) := by
    rw [Bool.eq_iff_iff]; simp; omega
  have up (n : Nat) : (decide (n ≤ b.toNat) && decide (n ≤ a.toNat)) = decide (n ≤ a.toNat) := by
    rw [Bool.and_comm]; exact down n
  constructor <;> simp only [asOf, List.filter_filter, down, up]

theorem asOf_idempotent (s : Store) (a : EventId) : asOf (asOf s a) a = asOf s a :=
  (asOf_asOf s a a (Nat.le_refl _)).1

theorem asOf_monotone (s : Store) (a b : EventId) (h : a.toNat ≤ b.toNat) :
    (asOf s a).events.Sublist (asOf s b).events ∧ (asOf s a).kinds.Sublist (asOf s b).kinds ∧
      (asOf s a).nodes.Sublist (asOf s b).nodes ∧
      (asOf s a).nodeKinds.Sublist (asOf s b).nodeKinds ∧
      (asOf s a).edges.Sublist (asOf s b).edges ∧
      (asOf s a).claims.Sublist (asOf s b).claims := by
  rw [← (asOf_asOf s a b h).1]
  exact ⟨List.filter_sublist, List.filter_sublist, List.filter_sublist, List.filter_sublist,
    List.filter_sublist, List.filter_sublist⟩

theorem event_id_bound (s : Store) (h : Inv s) :
    ∀ e ∈ s.events, 1 ≤ e.id.toNat ∧ e.id.toNat ≤ s.lastId.toNat := by
  intro e he
  have hm : e.id.toNat ∈ s.events.map fun e => e.id.toNat := List.mem_map.mpr ⟨e, he, rfl⟩
  have hd := h.dense
  unfold EventsDense at hd
  rw [hd, List.mem_reverse, List.mem_range'_1] at hm
  rw [lastId_length s h.dense]
  omega

theorem asOf_full (s : Store) (h : Inv s) (atId : EventId) (late : s.lastId.toNat ≤ atId.toNat) :
    asOf s atId = s := by
  have h1 : s.events.filter (fun e => decide (e.id.toNat ≤ atId.toNat)) = s.events :=
    List.filter_eq_self.mpr fun e he => decide_eq_true
      (Nat.le_trans (event_id_bound s h e he).2 late)
  have h2 : s.kinds.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.kinds :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.kindIds r hr).2 late)
  have h3 : s.nodes.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.nodes :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.nodeIds r hr).2 late)
  have h4 : s.nodeKinds.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.nodeKinds :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.nodeKindIds r hr).2 late)
  have h5 : s.edges.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.edges :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.edgeIds r hr).2 late)
  have h6 : s.claims.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.claims :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.claimIds r hr).2 late)
  simp only [asOf, h1, h2, h3, h4, h5, h6]

theorem asOf_lastId (s : Store) (h : Inv s) : asOf s s.lastId = s :=
  asOf_full s h s.lastId (Nat.le_refl _)

theorem asOf_zero (s : Store) (h : Inv s) : asOf s 0 = ⟨[], [], [], [], [], []⟩ := by
  have z : (0 : UInt64).toNat = 0 := rfl
  have h1 : s.events.filter (fun e => decide (e.id.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun e he => by
      have := (event_id_bound s h e he).1; simp [z]; omega
  have h2 : s.kinds.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.kindIds r hr).1; simp [z]; omega
  have h3 : s.nodes.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.nodeIds r hr).1; simp [z]; omega
  have h4 : s.nodeKinds.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.nodeKindIds r hr).1; simp [z]; omega
  have h5 : s.edges.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.edgeIds r hr).1; simp [z]; omega
  have h6 : s.claims.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.claimIds r hr).1; simp [z]; omega
  simp only [asOf, h1, h2, h3, h4, h5, h6]

theorem step_next_id (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') : (s.lastId + 1).toNat = s.lastId.toNat + 1 :=
  nextId_toNat s ((step_ok_iff _ _ _ _).mp hs).1.idFree

theorem asOf_step (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (atId : EventId) (early : atId.toNat ≤ s.lastId.toNat) :
    asOf s' atId = asOf s atId := by
  have next := step_next_id s s' ts op hs
  obtain ⟨ks, ns, nks, es, cs, h1, h2, h3, h4, h5, h6, k, n, nk, e, c⟩ :=
    step_appends s s' ts op hs
  have drop {α : Type} (l : List α) (f : α → EventId) (hl : ∀ r ∈ l, f r = s.lastId + 1) :
      l.filter (fun r => decide ((f r).toNat ≤ atId.toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by rw [hl r hr, next]; simp; omega
  have he : ¬ (s.lastId + 1).toNat ≤ atId.toNat := by omega
  simp only [asOf, h1, h2, h3, h4, h5, h6, List.filter_append, List.filter_cons, he, decide_false,
    drop ks KindRow.eventId k, drop ns NodeRow.eventId n, drop nks NodeKindRow.eventId nk,
    drop es EdgeRow.eventId e, drop cs ClaimRow.eventId c, List.nil_append, Bool.false_eq_true,
    ite_false]

theorem asOf_reachable (s : Store) (h : Reachable s) (atId : EventId) (some_ : 1 ≤ atId.toNat) :
    Reachable (asOf s atId) := by
  induction h with
  | genesis t0 =>
    rw [asOf_full _ (genesis_inv t0) atId (by simpa [genesis, State.lastId] using some_)]
    exact .genesis t0
  | step s s' ts op before accepted ih =>
    by_cases early : atId.toNat ≤ s.lastId.toNat
    · rw [asOf_step s s' ts op accepted atId early]; exact ih
    · have hr := Reachable.step s s' ts op before accepted
      have hl : s'.lastId = s.lastId + 1 := by
        obtain ⟨_, _, _, _, _, h1, _⟩ := step_appends s s' ts op accepted
        simp [State.lastId, h1]
      rw [asOf_full s' (reachable_inv s' hr) atId
        (by rw [hl, step_next_id s s' ts op accepted]; omega)]
      exact hr

theorem asOf_inv (s : Store) (h : Reachable s) (atId : EventId) (some_ : 1 ≤ atId.toNat) :
    Inv (asOf s atId) :=
  reachable_inv _ (asOf_reachable s h atId some_)

theorem write_steps (s s' : Store) (now : Timestamp) (op : Op KindName) (e : LogEvent)
    (h : write s now op = .ok (e, s')) : step s (effectiveTime s now) op = .ok s' := by
  unfold write at h
  dsimp only at h
  split at h
  · cases h
  · rename_i s1 hs
    simp only [Except.ok.injEq, Prod.mk.injEq] at h
    rw [hs, h.2]

theorem written_length (log : List LogEvent) (s : Store) (h : Written log s) :
    s.lastId.toNat = log.length :=
  (replay_ids_and_times log s (written_replays log s h)).2.2

theorem written_reachable (log : List LogEvent) (s : Store) (h : Written log s) : Reachable s :=
  good_reachable none (some s) log
    ((replay_succeeds_iff_good _ _ _).mp (written_replays log s h)) (by simp) s rfl

theorem asOf_is_prefix_replay (log : List LogEvent) (s : Store) (h : Written log s)
    (atId : EventId) (some_ : 1 ≤ atId.toNat) :
    replay (log.take atId.toNat) = ⟨some (asOf s atId), none⟩ := by
  induction h with
  | start t0 range =>
    have hw := Written.start t0 range
    rw [List.take_of_length_le (by simpa using some_), written_replays _ _ hw,
      asOf_full _ (genesis_inv t0) atId (by simpa [genesis, State.lastId] using some_)]
  | write log s now op e s' before clock range accepted ih =>
    have hw := Written.write log s now op e s' before clock range accepted
    have hl := written_length log s before
    by_cases early : atId.toNat ≤ s.lastId.toNat
    · rw [List.take_append_of_le_length (by omega), ih,
        asOf_step s s' _ op (write_steps s s' now op e accepted) atId early]
    · have hn := written_length _ _ hw
      rw [List.length_append, List.length_singleton] at hn
      rw [List.take_of_length_le (by rw [List.length_append, List.length_singleton]; omega),
        written_replays _ _ hw, asOf_full s' (reachable_inv _ (written_reachable _ _ hw)) atId
          (by omega)]

theorem asOf_stable (log more : List LogEvent) (s s' : Store) (h : Written log s)
    (h' : Written (log ++ more) s') (atId : EventId) (some_ : 1 ≤ atId.toNat)
    (early : atId.toNat ≤ s.lastId.toNat) : asOf s' atId = asOf s atId := by
  have h1 := asOf_is_prefix_replay _ _ h atId some_
  have h2 := asOf_is_prefix_replay _ _ h' atId some_
  have hl := written_length _ _ h
  rw [List.take_append_of_le_length (by omega), h1] at h2
  exact (Option.some.inj (Outcome.mk.inj h2).1).symm

theorem observe_prefix (log : List LogEvent) (s s' : Store) (h : Written log s) (atId : EventId)
    (some_ : 1 ≤ atId.toNat) (past : replay (log.take atId.toNat) = ⟨some s', none⟩)
    (ts : Timestamp) : observe (asOf s atId) ts = observe s' ts := by
  rw [asOf_is_prefix_replay log s h atId some_] at past
  rw [Option.some.inj (Outcome.mk.inj past).1]

theorem kindsOf_iff (s : Store) (h : Inv s) (k : KindName) :
    k ∈ kindsOf s ↔ KindActive s.kinds k := activeKinds_iff s h k

theorem unknownKinds_iff (s : Store) (names : List KindName) (k : KindName) :
    k ∈ unknownKinds s names ↔ k ∈ names ∧ ¬ KindListed s.kinds k := by
  have hp := List.mergeSort_perm (names.filter fun n => !kindKnown s.kinds n).eraseDups (· ≤ ·)
  rw [unknownKinds, hp.mem_iff, List.mem_eraseDups, List.mem_filter]
  constructor
  · rintro ⟨hmem, hknown⟩
    refine ⟨hmem, ?_⟩
    cases hk : kindKnown s.kinds k
    · exact (not_iff_false (kindKnown_iff _ _)).mp hk
    · simp [hk] at hknown
  · rintro ⟨hmem, hnl⟩
    refine ⟨hmem, ?_⟩
    cases hk : kindKnown s.kinds k
    · rfl
    · exact absurd ((kindKnown_iff _ _).mp hk) hnl

theorem unknownKinds_step (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (names : List KindName) (k : KindName)
    (hk : k ∈ unknownKinds s' names) : k ∈ unknownKinds s names := by
  have h1 := (unknownKinds_iff s' names k).mp hk
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  have listed : ¬ KindListed s.kinds k := by
    intro hl
    apply h1.2
    cases hv.rule with
    | addKind j _ _ =>
      rcases hl with ⟨r, hr, hk'⟩
      exact ⟨r, by simp [apply, applyKinds]; exact .inr hr, hk'⟩
    | retireKind j _ _ =>
      rcases hl with ⟨r, hr, hk'⟩
      exact ⟨r, by simp [apply, applyKinds]; exact .inr hr, hk'⟩
    | _ => simpa [apply, applyKinds, KindListed] using hl
  exact (unknownKinds_iff s names k).mpr ⟨h1.1, listed⟩

theorem kindsOf_nodup (s : Store) (h : Inv s) : (kindsOf s).Nodup := by
  unfold kindsOf activeKinds
  rw [List.Nodup, List.pairwise_reverse, List.pairwise_map, List.pairwise_filter]
  refine h.kindLife.imp ?_
  intro a b hab ha _ same
  have := (hab same.symm).1
  simp [this] at ha

theorem currentNodeKinds_eq_sorted (s : Store) (n : NodeId) :
    currentNodeKinds s n =
      ((s.nodeKinds.filter fun r => r.node == n).foldl
        (fun acc r =>
          if acc.any fun p => p.1 == r.kind then acc
          else
            match r.action with
            | .set v => (r.kind, v) :: acc
            | .unset => acc)
        []).mergeSort kindPairLe := rfl

theorem nodeByKey_unique (s : Store) (_h : Inv s) (key : String) (v1 v2 : NodeView)
    (h1 : nodeByKey s key = some v1) (h2 : nodeByKey s key = some v2) : v1 = v2 := by
  rw [h1] at h2; cases h2; rfl

theorem readyFiltered_subset_ready (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) :
    ∀ v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf, v ∈ ready s ts := by
  intro v hv
  simp [readyFiltered] at hv
  exact hv.1

theorem readyFiltered_blocking_sound (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) (v : NodeView)
    (hv : v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf) :
    blockedBy s v.node dependsOn doneKinds = false := by
  simp [readyFiltered, List.mem_filter] at hv
  simpa using hv.2.2

theorem entityType_unknown_of_missing (s : Store) (id : EventId)
    (h : (s.events.any fun e => e.id == id) = false) : entityType s id = .unknown := by
  simp [entityType, h]

theorem activeClaims_iff (s : Store) (ts : Timestamp) (r : ClaimRow) :
    r ∈ activeClaims s ts ↔ LiveLease s ts r := by
  simp only [activeClaims, List.mem_reverse, List.mem_filter, Bool.and_eq_true, beq_iff_eq,
    Bool.not_eq_true', decide_eq_true_eq, LiveLease, not_iff_false (claimRetired_iff s r.claim)]
  constructor
  · rintro ⟨h1, ⟨h2, h3⟩, h4⟩; exact ⟨h1, h2, h3, h4⟩
  · rintro ⟨h1, h2, h3, h4⟩; exact ⟨h1, ⟨h2, h3⟩, h4⟩

theorem activeClaims_unique (s : Store) (h : Inv s) (ts : Timestamp) (now : s.lastTime ≤ ts)
    (a b : ClaimRow) (ha : a ∈ activeClaims s ts) (hb : b ∈ activeClaims s ts)
    (same : a.node = b.node) : a = b :=
  one_live_lease_per_node s h ts now a b ((activeClaims_iff s ts a).mp ha)
    ((activeClaims_iff s ts b).mp hb) same

end RevisedAlgebra
