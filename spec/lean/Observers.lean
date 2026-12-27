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

def listedNodeKinds (s : Store) (n : NodeId) : List KindName :=
  ((s.nodeKinds.filter fun r => r.node == n).map (·.kind)).eraseDups

def currentNodeKinds (s : Store) (n : NodeId) : List (KindName × Option String) :=
  ((listedNodeKinds s n).filterMap fun k =>
    match s.latestNodeKind n k with
    | some r =>
      match r.action with
      | .set v => some (k, v)
      | .unset => none
    | none => none).mergeSort kindPairLe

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
  obtain ⟨ks, ns, nks, es, cs, h1, h2, h3, h4, h5, h6, k, n, nk, e, c, _⟩ :=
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

theorem kindPairLe_trans (a b c : KindName × Option String)
    (hab : kindPairLe a b = true) (hbc : kindPairLe b c = true) : kindPairLe a c = true := by
  simp only [kindPairLe, decide_eq_true_eq] at hab hbc ⊢
  exact Std.le_trans hab hbc

theorem kindPairLe_total (a b : KindName × Option String) :
    kindPairLe a b || kindPairLe b a := by
  simp only [kindPairLe]
  cases Std.le_total (a := a.1) (b := b.1) with
  | inl h => simp [h]
  | inr h => simp [h]

theorem listedNodeKinds_mem (s : Store) (n : NodeId) (k : KindName) :
    k ∈ listedNodeKinds s n ↔ ∃ r ∈ s.nodeKinds, r.node = n ∧ r.kind = k := by
  simp only [listedNodeKinds, List.mem_eraseDups, List.mem_map, List.mem_filter, beq_iff_eq]
  constructor
  · rintro ⟨r, ⟨hr, hn⟩, hk⟩
    exact ⟨r, hr, hn, hk⟩
  · rintro ⟨r, hr, hn, hk⟩
    exact ⟨r, ⟨hr, hn⟩, hk⟩

theorem latestNodeKind_listed (s : Store) (n : NodeId) (k : KindName) (r : NodeKindRow KindName)
    (h : s.latestNodeKind n k = some r) : r.node = n ∧ r.kind = k ∧ r ∈ s.nodeKinds := by
  have hr := List.mem_of_find?_eq_some h
  have hp := List.find?_some h
  simp only [Bool.and_eq_true, beq_iff_eq] at hp
  exact ⟨hp.1, hp.2, hr⟩

theorem currentNodeKinds_raw_mem (s : Store) (n : NodeId) (k : KindName) (v : Option String) :
    (k, v) ∈ (listedNodeKinds s n).filterMap (fun name =>
      match s.latestNodeKind n name with
      | some r =>
        match r.action with
        | .set val => some (name, val)
        | .unset => none
      | none => none) ↔
      ∃ r, s.latestNodeKind n k = some r ∧ r.action = .set v := by
  rw [List.mem_filterMap]
  constructor
  · rintro ⟨name, _, hm⟩
    cases hl : s.latestNodeKind n name with
    | none => simp [hl] at hm
    | some r =>
      cases ha : r.action with
      | unset => simp [hl, ha] at hm
      | set val =>
        simp [hl, ha] at hm
        obtain ⟨rfl, rfl⟩ := hm
        exact ⟨r, hl, ha⟩
  · rintro ⟨r, hl, ha⟩
    have listed := latestNodeKind_listed s n k r hl
    refine ⟨k, (listedNodeKinds_mem s n k).mpr ⟨r, listed.2.2, listed.1, listed.2.1⟩, ?_⟩
    simp [hl, ha]

theorem currentNodeKinds_mem (s : Store) (n : NodeId) (k : KindName) (v : Option String) :
    (k, v) ∈ currentNodeKinds s n ↔
      ∃ r, s.latestNodeKind n k = some r ∧ r.action = .set v := by
  have hp := List.mergeSort_perm
    ((listedNodeKinds s n).filterMap fun name =>
      match s.latestNodeKind n name with
      | some r =>
        match r.action with
        | .set val => some (name, val)
        | .unset => none
      | none => none) kindPairLe
  rw [currentNodeKinds, hp.mem_iff, currentNodeKinds_raw_mem]

theorem currentNodeKinds_sorted (s : Store) (n : NodeId) :
    (currentNodeKinds s n).Pairwise fun a b => kindPairLe a b = true :=
  List.pairwise_mergeSort kindPairLe_trans kindPairLe_total _

theorem nodup_filterMap_keys (xs : List KindName) (f : KindName → Option (Option String))
    (h : xs.Nodup) : ((xs.filterMap fun k => (f k).map fun v => (k, v)).map Prod.fst).Nodup := by
  induction xs with
  | nil => simp
  | cons x xs ih =>
    have hx := List.nodup_cons.mp h
    cases hf : f x with
    | none =>
      simp [List.filterMap_cons, hf]
      exact ih hx.2
    | some v =>
      simp [List.filterMap_cons, hf]
      refine ⟨?_, ih hx.2⟩
      intro hm
      exact hx.1 hm

theorem eraseDups_nodup {α : Type} [BEq α] [LawfulBEq α] (l : List α) : l.eraseDups.Nodup := by
  match l with
  | [] => simp
  | a :: as =>
    rw [List.eraseDups_cons]
    refine List.nodup_cons.mpr ⟨?_, eraseDups_nodup (as.filter fun b => !b == a)⟩
    · intro hm
      have hmem : a ∈ as.filter (fun b => !b == a) := (List.mem_eraseDups).mp hm
      simp at hmem
termination_by l.length
decreasing_by
  simp
  exact Nat.lt_succ_of_le (List.length_filter_le _ _)

theorem listedNodeKinds_nodup (s : Store) (n : NodeId) : (listedNodeKinds s n).Nodup :=
  eraseDups_nodup _

theorem currentNodeKinds_nodup (s : Store) (n : NodeId) :
    ((currentNodeKinds s n).map Prod.fst).Nodup := by
  have hp := List.mergeSort_perm
    ((listedNodeKinds s n).filterMap fun name =>
      match s.latestNodeKind n name with
      | some r =>
        match r.action with
        | .set val => some (name, val)
        | .unset => none
      | none => none) kindPairLe
  have hmap := hp.map Prod.fst
  rw [currentNodeKinds, hmap.nodup_iff]
  have hshape :
      (listedNodeKinds s n).filterMap (fun name =>
        match s.latestNodeKind n name with
        | some r =>
          match r.action with
          | .set val => some (name, val)
          | .unset => none
        | none => none) =
      (listedNodeKinds s n).filterMap (fun name =>
        (match s.latestNodeKind n name with
          | some r =>
            match r.action with
            | .set val => some val
            | .unset => none
          | none => none).map fun v => (name, v)) := by
    induction listedNodeKinds s n with
    | nil => rfl
    | cons name rest ih =>
      simp only [List.filterMap_cons]
      cases hl : s.latestNodeKind n name with
      | none => simp [hl, ih]
      | some r =>
        cases ha : r.action with
        | unset => simp [hl, ha, ih]
        | set val => simp [hl, ha, ih]
  rw [hshape]
  exact nodup_filterMap_keys (listedNodeKinds s n) _ (listedNodeKinds_nodup s n)

theorem currentNodeKinds_hasKind (s : Store) (n : NodeId) (k : KindName)
    (hlive : s.nodeLive n = true) :
    (∃ v, (k, v) ∈ currentNodeKinds s n) ↔ s.nodeHasKind n k = true := by
  constructor
  · rintro ⟨v, hv⟩
    obtain ⟨r, hl, ha⟩ := (currentNodeKinds_mem s n k v).mp hv
    simp [State.nodeHasKind, hlive, hl, ha, NodeKindAction.isSet]
  · intro hk
    simp only [State.nodeHasKind, Bool.and_eq_true] at hk
    cases hl : s.latestNodeKind n k with
    | none => simp [hl] at hk
    | some r =>
      cases ha : r.action with
      | unset => simp [hl, ha, NodeKindAction.isSet] at hk
      | set v =>
        exact ⟨v, (currentNodeKinds_mem s n k v).mpr ⟨r, hl, ha⟩⟩

theorem nodeByKey_unique (s : Store) (h : Inv s) (key : String) (n1 n2 : NodeId)
    (h1 : ∃ r ∈ s.nodes, r.action = .create (some key) ∧ r.node = n1)
    (h2 : ∃ r ∈ s.nodes, r.action = .create (some key) ∧ r.node = n2) : n1 = n2 := by
  obtain ⟨r1, hr1, ha1, hn1⟩ := h1
  obtain ⟨r2, hr2, ha2, hn2⟩ := h2
  rcases pairwise_split h.uniqueKey hr1 hr2 with e | pw | pw
  · exact hn1.symm.trans (congrArg NodeRow.node e ▸ hn2)
  · exact absurd ha2 (pw key ha1)
  · exact absurd ha1 (pw key ha2)

theorem readyFiltered_subset_ready (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) :
    ∀ v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf, v ∈ ready s ts := by
  intro v hv
  simp [readyFiltered] at hv
  exact hv.1

theorem blockedBy_iff (s : Store) (n : NodeId) (dependsOn doneKinds : List KindName) :
    blockedBy s n dependsOn doneKinds = true ↔
      ∃ e ∈ activeEdges s,
        e.src = n ∧ (dependsOn = [] ∨ e.kind ∈ dependsOn) ∧
          nodeLive s e.dst = true ∧ ∀ k ∈ doneKinds, s.nodeHasKind e.dst k = false := by
  simp only [blockedBy, List.any_eq_true, Bool.and_eq_true, beq_iff_eq, Bool.or_eq_true,
    List.isEmpty_iff, decide_eq_true_eq]
  constructor
  · rintro ⟨e, he, ⟨⟨hs, hd⟩, hl⟩, hdone⟩
    refine ⟨e, he, hs, ?_, hl, ?_⟩
    · cases dependsOn with
      | nil => exact Or.inl rfl
      | cons k ks =>
        have : e.kind ∈ k :: ks := by
          simpa [List.contains_iff_mem] using hd
        exact Or.inr this
    · intro k hk
      have hfalse : (doneKinds.any fun name => s.nodeHasKind e.dst name) = false := by
        simpa using hdone
      have := (List.any_eq_false.mp hfalse) k hk
      simpa using this
  · rintro ⟨e, he, hs, hd, hl, hdone⟩
    refine ⟨e, he, ⟨⟨hs, ?_⟩, hl⟩, ?_⟩
    · cases hd with
      | inl hempty => simp [hempty]
      | inr hmem =>
        cases dependsOn with
        | nil => cases hmem
        | cons k ks => simp [hmem]
    · simp only [Bool.not_eq_true']
      exact List.any_eq_false.mpr fun k hk => by simpa using hdone k hk

theorem readyFiltered_blocking_sound (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) (v : NodeView)
    (hv : v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf) :
    blockedBy s v.node dependsOn doneKinds = false ∧
      ¬ ∃ e ∈ activeEdges s,
        e.src = v.node ∧ (dependsOn = [] ∨ e.kind ∈ dependsOn) ∧
          nodeLive s e.dst = true ∧ ∀ k ∈ doneKinds, s.nodeHasKind e.dst k = false := by
  simp [readyFiltered, List.mem_filter] at hv
  have hb : blockedBy s v.node dependsOn doneKinds = false := by simpa using hv.2.2
  refine ⟨hb, ?_⟩
  intro hex
  have := (blockedBy_iff s v.node dependsOn doneKinds).mpr hex
  simp [hb] at this

theorem readyFiltered_empty_filters (s : Store) (ts : Timestamp) :
    readyFiltered s ts [] [] [] [] [] =
      (ready s ts).filter fun view => !blockedBy s view.node [] [] := by
  simp [readyFiltered, hasAll, hasAny, hasNone]

theorem unclaimedFiltered_empty (s : Store) (ts : Timestamp) :
    unclaimedFiltered s ts [] [] [] = ready s ts := by
  simp [unclaimedFiltered, hasAll, hasAny, hasNone]

theorem entityType_unknown_of_missing (s : Store) (id : EventId)
    (h : (s.events.any fun e => e.id == id) = false) : entityType s id = .unknown := by
  simp [entityType, h]

theorem entityType_unknown_iff (s : Store) (id : EventId) :
    entityType s id = .unknown ↔ (s.events.any fun e => e.id == id) = false := by
  constructor
  · intro h
    cases he : s.events.any fun e => e.id == id
    · rfl
    · have hne : entityType s id ≠ .unknown := by
        unfold entityType
        simp [he]
        split
        · intro hh; cases hh
        · cases hf : s.kinds.find? (fun r => r.eventId == id) with
          | none =>
            simp [hf]
            split
            · split <;> intro hh <;> cases hh
            · split
              · split <;> intro hh <;> cases hh
              · split
                · split <;> intro hh <;> cases hh
                · intro hh; cases hh
          | some r =>
            simp [hf]
            split
            · split <;> intro hh <;> cases hh
            · intro hh; cases hh
      exact absurd h hne
  · exact entityType_unknown_of_missing s id

theorem unknownKinds_sorted (s : Store) (names : List KindName) :
    (unknownKinds s names).Pairwise (· ≤ ·) := by
  have hs := List.pairwise_mergeSort (le := fun a b : KindName => decide (a ≤ b))
    (fun _ _ _ hab hbc => by
      simp only [decide_eq_true_eq] at hab hbc ⊢
      exact Std.le_trans hab hbc)
    (fun a b => by
      cases Std.le_total (a := a) (b := b) with
      | inl h => simp [h]
      | inr h => simp [h])
    ((names.filter fun n => !kindKnown s.kinds n).eraseDups)
  exact hs.imp fun h => of_decide_eq_true h

theorem unknownKinds_nodup (s : Store) (names : List KindName) : (unknownKinds s names).Nodup := by
  have hp := List.mergeSort_perm (names.filter fun n => !kindKnown s.kinds n).eraseDups (· ≤ ·)
  rw [unknownKinds, hp.nodup_iff]
  exact eraseDups_nodup _

theorem nodesFiltered_iff (s : Store) (allOf anyOf noneOf : List KindName)
    (valueKind : Option KindName) (value : Option String) (v : NodeView) :
    v ∈ nodesFiltered s allOf anyOf noneOf valueKind value ↔
      v ∈ activeNodes s ∧ hasAll v allOf = true ∧ hasAny v anyOf = true ∧
        hasNone v noneOf = true ∧ matchesValue v valueKind value = true := by
  simp [nodesFiltered, List.mem_filter, Bool.and_eq_true, and_assoc]

theorem edgesFiltered_iff (s : Store) (kind : Option KindName) (src dst : Option NodeId)
    (e : EdgeView) :
    e ∈ edgesFiltered s kind src dst ↔
      e ∈ activeEdges s ∧
        (match kind with | none => true | some k => e.kind == k) = true ∧
        (match src with | none => true | some n => e.src == n) = true ∧
        (match dst with | none => true | some n => e.dst == n) = true := by
  simp [edgesFiltered, List.mem_filter, Bool.and_eq_true, and_assoc]

theorem claimsFiltered_iff (s : Store) (ts : Timestamp) (node : Option NodeId) (r : ClaimRow) :
    r ∈ claimsFiltered s ts node ↔
      r ∈ activeClaims s ts ∧ (match node with | none => true | some n => r.node == n) = true := by
  simp [claimsFiltered, List.mem_filter]

theorem unclaimedFiltered_iff (s : Store) (ts : Timestamp) (allOf anyOf noneOf : List KindName)
    (v : NodeView) :
    v ∈ unclaimedFiltered s ts allOf anyOf noneOf ↔
      v ∈ ready s ts ∧ hasAll v allOf = true ∧ hasAny v anyOf = true ∧ hasNone v noneOf = true := by
  simp [unclaimedFiltered, List.mem_filter, Bool.and_eq_true, and_assoc]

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

theorem fact_life_live (known retired : Bool) :
    (if known then some (lifeOf retired) else none) = some .live ↔ known = true ∧ retired = false := by
  cases known <;> cases retired <;> simp [lifeOf]

theorem kindsOf_facts (s : Store) (h : Inv s) (k : KindName) :
    k ∈ kindsOf s ↔ (facts s).kind k = some .live := by
  rw [kindsOf_iff s h]
  simp only [facts]
  rw [fact_life_live]
  simp [KindActive, kindKnown_iff, not_iff_false (kindRetired_iff s.kinds k)]

theorem step_rows_sorted (s s' : Store) (inv : Inv s) (sorted : RowsSorted s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') : RowsSorted s' := by
  have next := step_next_id s s' ts op hs
  obtain ⟨_, rfl⟩ := (step_ok_iff _ _ _ _).mp hs
  have n : ∀ r ∈ s.nodes, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (inv.nodeIds r hr).2; omega
  have nk : ∀ r ∈ s.nodeKinds, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (inv.nodeKindIds r hr).2; omega
  have e : ∀ r ∈ s.edges, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (inv.edgeIds r hr).2; omega
  have c : ∀ r ∈ s.claims, r.eventId.toNat ≤ (s.lastId + 1).toNat := fun r hr => by
    have := (inv.claimIds r hr).2; omega
  cases op with
  | addKind k => exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, sorted.claims⟩
  | retireKind k => exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, sorted.claims⟩
  | createNode key k v =>
    exact ⟨List.pairwise_cons.mpr ⟨n, sorted.nodes⟩, List.pairwise_cons.mpr ⟨nk, sorted.nodeKinds⟩,
      sorted.edges, sorted.claims⟩
  | setNodeKind m k v =>
    exact ⟨sorted.nodes, List.pairwise_cons.mpr ⟨nk, sorted.nodeKinds⟩, sorted.edges, sorted.claims⟩
  | unsetNodeKind m k =>
    exact ⟨sorted.nodes, List.pairwise_cons.mpr ⟨nk, sorted.nodeKinds⟩, sorted.edges, sorted.claims⟩
  | retireNode m =>
    exact ⟨List.pairwise_cons.mpr ⟨n, sorted.nodes⟩, sorted.nodeKinds, sorted.edges, sorted.claims⟩
  | createEdge a b k =>
    exact ⟨sorted.nodes, sorted.nodeKinds, List.pairwise_cons.mpr ⟨e, sorted.edges⟩, sorted.claims⟩
  | labelEdge x k =>
    simp only [apply, applyEdges]
    split
    · exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, sorted.claims⟩
    · exact ⟨sorted.nodes, sorted.nodeKinds, List.pairwise_cons.mpr ⟨e, sorted.edges⟩, sorted.claims⟩
  | retireEdge x =>
    simp only [apply, applyEdges]
    split
    · exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, sorted.claims⟩
    · exact ⟨sorted.nodes, sorted.nodeKinds, List.pairwise_cons.mpr ⟨e, sorted.edges⟩, sorted.claims⟩
  | acquireClaim m h x =>
    exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, List.pairwise_cons.mpr ⟨c, sorted.claims⟩⟩
  | retireClaim x =>
    simp only [apply, applyClaims]
    split
    · exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, sorted.claims⟩
    · exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, List.pairwise_cons.mpr ⟨c, sorted.claims⟩⟩
  | transferClaim o h x =>
    simp only [apply, applyClaims]
    split
    · exact ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, sorted.claims⟩
    · refine ⟨sorted.nodes, sorted.nodeKinds, sorted.edges, List.pairwise_cons.mpr ⟨?_,
        List.pairwise_cons.mpr ⟨c, sorted.claims⟩⟩⟩
      intro r hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact Nat.le_refl _
      · exact c r hr

theorem rows_sorted (s : Store) (h : Reachable s) : RowsSorted s := by
  induction h with
  | genesis t0 => exact ⟨.nil, .nil, .nil, .nil⟩
  | step s s' ts op before accepted ih =>
    exact step_rows_sorted s s' (reachable_inv s before) ih ts op accepted

theorem nodeView_some (s : Store) (n : NodeId) (v : NodeView) :
    nodeView s n = some v ↔
      v.node = n ∧ s.nodeLive n = true ∧ v.key = nodeBirthKey s n ∧
        v.kinds = currentNodeKinds s n := by
  unfold nodeView
  split
  · rename_i hlive
    constructor
    · intro hv; cases hv; exact ⟨rfl, hlive, rfl, rfl⟩
    · rintro ⟨hn, _, hk, hv⟩
      cases v
      simp_all
  · rename_i hlive
    constructor
    · intro hv; cases hv
    · rintro ⟨_, hl, _, _⟩; simp [hl] at hlive

theorem activeNodes_iff (s : Store) (h : Inv s) (v : NodeView) :
    v ∈ activeNodes s ↔
      s.nodeLive v.node = true ∧ v.key = nodeBirthKey s v.node ∧
        v.kinds = currentNodeKinds s v.node := by
  simp only [activeNodes, List.mem_filterMap, List.mem_reverse, List.mem_filter, beq_iff_eq]
  constructor
  · rintro ⟨b, _, hv⟩
    obtain ⟨h1, h2, h3, h4⟩ := (nodeView_some s _ v).mp hv
    exact ⟨by simpa [h1] using h2, by simpa [h1] using h3, by simpa [h1] using h4⟩
  · rintro ⟨hlive, hkey, hkinds⟩
    have hknown : s.nodeKnown v.node = true := by
      have := hlive
      simp [State.nodeLive, Bool.and_eq_true] at this
      exact this.1
    obtain ⟨r, hr, hn, hid, _⟩ := node_id_is_event_id s h v.node ((nodeKnown_iff s v.node).mp hknown)
    refine ⟨r, ⟨hr, ?_⟩, ?_⟩
    · simp [hid, hn]
    · rw [hn]
      exact (nodeView_some s v.node v).mpr ⟨rfl, hlive, hkey, hkinds⟩

theorem activeNodes_complete (s : Store) (h : Inv s) (n : NodeId) :
    (∃ v ∈ activeNodes s, v.node = n) ↔ s.nodeLive n = true := by
  constructor
  · rintro ⟨v, hv, rfl⟩
    exact ((activeNodes_iff s h v).mp hv).1
  · intro live
    refine ⟨⟨n, nodeBirthKey s n, currentNodeKinds s n⟩, ?_, rfl⟩
    exact (activeNodes_iff s h _).mpr ⟨live, rfl, rfl⟩

theorem activeNodes_facts (s : Store) (h : Inv s) (n : NodeId) :
    (∃ v ∈ activeNodes s, v.node = n) ↔ (facts s).node n = some .live := by
  rw [activeNodes_complete s h]
  simp only [facts]
  rw [fact_life_live]
  simp [State.nodeLive, Bool.and_eq_true, Bool.not_eq_true']

theorem nodeView_node (s : Store) (n : NodeId) (v : NodeView) (h : nodeView s n = some v) :
    v.node = n :=
  ((nodeView_some s n v).mp h).1

theorem activeNodes_sorted (s : Store) (h : Reachable s) :
    (activeNodes s).Pairwise fun a b => a.node.toNat < b.node.toNat := by
  unfold activeNodes
  rw [List.pairwise_filterMap, List.pairwise_reverse, List.pairwise_filter]
  refine (rows_sorted s h).nodes.imp ?_
  intro newer older lt hn ho v hv w hw
  rw [nodeView_node _ _ _ hv, nodeView_node _ _ _ hw, ← beq_iff_eq.mp hn, ← beq_iff_eq.mp ho]
  exact lt

theorem edgeView_some (s : Store) (e : EdgeId) (v : EdgeView) :
    edgeView s e = some v ↔
      v.edge = e ∧ nodeLive s v.src = true ∧ nodeLive s v.dst = true ∧
        s.edgeRetired e = false ∧
          ∃ r, s.edges.find? (fun q => q.edge == e) = some r ∧ r.src = v.src ∧ r.dst = v.dst ∧
            r.entry = .linked v.kind := by
  unfold edgeView
  cases hf : s.edges.find? (fun r => r.edge == e) with
  | none =>
    constructor
    · intro hv; cases hv
    · rintro ⟨_, _, _, _, r, hr, _⟩
      simp [hf] at hr
  | some r =>
    have hre : r.edge = e := by simpa using List.find?_some hf
    cases hentry : r.entry with
    | retired =>
      constructor
      · intro hv; simp [hentry] at hv
      · rintro ⟨_, _, _, _, q, hq, _, _, hlinked⟩
        simp [hf] at hq
        cases hq
        simp [hentry] at hlinked
    | linked k =>
      by_cases hlive : (nodeLive s r.src && nodeLive s r.dst && !s.edgeRetired e) = true
      · simp only [Bool.and_eq_true, Bool.not_eq_true'] at hlive
        constructor
        · intro hv
          simp [hentry, hlive] at hv
          cases hv
          exact ⟨rfl, hlive.1.1, hlive.1.2, hlive.2, r, rfl, rfl, rfl, hentry⟩
        · rintro ⟨he, hs, hd, hg, q, hq, hqs, hqd, hqk⟩
          simp [hf] at hq
          cases hq
          have hk : k = v.kind := by
            rw [hentry] at hqk
            cases hqk
            rfl
          subst hk
          subst he
          simp [hentry, hs, hd, hg, hqs, hqd]
      · constructor
        · intro hv
          unfold edgeView at hv
          simp [hf, hentry, hlive] at hv
        · rintro ⟨he, hs, hd, hg, q, hq, hqs, hqd, _⟩
          simp [hf] at hq
          cases hq
          have : (nodeLive s r.src && nodeLive s r.dst && !s.edgeRetired e) = true := by
            simp [hqs, hqd, hs, hd, hg, he]
          exact absurd this hlive

theorem activeEdges_iff (s : Store) (h : Inv s) (v : EdgeView) :
    v ∈ activeEdges s ↔
      s.edgeRetired v.edge = false ∧ nodeLive s v.src = true ∧ nodeLive s v.dst = true ∧
        ∃ r, s.edges.find? (fun q => q.edge == v.edge) = some r ∧
          r.src = v.src ∧ r.dst = v.dst ∧ r.entry = .linked v.kind := by
  simp only [activeEdges, List.mem_filterMap, List.mem_reverse, List.mem_filter, beq_iff_eq]
  constructor
  · rintro ⟨b, ⟨hb, hbid⟩, hv⟩
    obtain ⟨h1, h2, h3, h4, r, hr, h5, h6, h7⟩ := (edgeView_some s b.edge v).mp hv
    have hbe : b.edge = v.edge := h1.symm
    exact ⟨by simpa [hbe] using h4, h2, h3, r, by simpa [hbe] using hr, h5, h6, h7⟩
  · rintro ⟨hg, hs, hd, r, hr, hsrc, hdst, hkind⟩
    have hmem := List.mem_of_find?_eq_some hr
    have hre : r.edge = v.edge := by simpa using List.find?_some hr
    obtain ⟨b, hb, hbe, hbid, _⟩ := edge_id_is_event_id s h v.edge
      ((edgeKnown_iff s v.edge).mp (List.any_eq_true.mpr ⟨r, hmem, by simp [hre]⟩))
    refine ⟨b, ⟨hb, ?_⟩, ?_⟩
    · simp [hbid, hbe]
    · rw [hbe]
      exact (edgeView_some s v.edge v).mpr ⟨rfl, hs, hd, hg, r, hr, hsrc, hdst, hkind⟩

theorem retired_node_hides_edges (s : Store) (n : NodeId) (gone : s.nodeRetired n = true) :
    ∀ v ∈ activeEdges s, v.src ≠ n ∧ v.dst ≠ n := by
  intro v hv
  simp only [activeEdges, List.mem_filterMap, List.mem_reverse, List.mem_filter] at hv
  obtain ⟨b, _, hv⟩ := hv
  have := (edgeView_some s b.edge v).mp hv
  constructor
  · intro eq
    have hl : nodeLive s n = true := by simpa [eq] using this.2.1
    simp [nodeLive, State.nodeLive, gone] at hl
  · intro eq
    have hl : nodeLive s n = true := by simpa [eq] using this.2.2.1
    simp [nodeLive, State.nodeLive, gone] at hl

theorem edgeView_edge (s : Store) (e : EdgeId) (v : EdgeView) (h : edgeView s e = some v) :
    v.edge = e :=
  ((edgeView_some s e v).mp h).1

theorem activeEdges_sorted (s : Store) (h : Reachable s) :
    (activeEdges s).Pairwise fun a b => a.edge.toNat < b.edge.toNat := by
  unfold activeEdges
  rw [List.pairwise_filterMap, List.pairwise_reverse, List.pairwise_filter]
  refine (rows_sorted s h).edges.imp ?_
  intro newer older lt hn ho v hv w hw
  rw [edgeView_edge _ _ _ hv, edgeView_edge _ _ _ hw, ← beq_iff_eq.mp hn, ← beq_iff_eq.mp ho]
  exact lt

theorem activeClaims_one_per_node (s : Store) (h : Inv s) (ts : Timestamp)
    (now : s.lastTime ≤ ts) : (activeClaims s ts).Pairwise fun a b => a.node ≠ b.node := by
  unfold activeClaims
  rw [List.pairwise_reverse, List.pairwise_filter]
  refine h.oneLease.imp ?_
  intro newer older one hn ho same
  simp only [Bool.and_eq_true, beq_iff_eq, Bool.not_eq_true', decide_eq_true_eq,
    not_iff_false (claimRetired_iff s _)] at hn ho
  rcases one hn.1.1 ho.1.1 same.symm with gone | past
  · exact ho.1.2 gone
  · exact absurd ho.2 (Int.not_lt.mpr (Int.le_trans past now))

theorem effective_after_last (s : Store) (now : Timestamp) :
    s.lastTime ≤ effectiveTime s now := by
  unfold effectiveTime
  split
  · assumption
  · exact Int.le_refl _

theorem activeClaims_now_one_per_node (s : Store) (h : Inv s) (now : Timestamp) :
    (activeClaims s (effectiveTime s now)).Pairwise fun a b => a.node ≠ b.node :=
  activeClaims_one_per_node s h _ (effective_after_last s now)

theorem activeClaims_held (s : Store) (ts : Timestamp) (n : NodeId) :
    (∃ r ∈ activeClaims s ts, r.node = n) ↔ s.nodeHeld n ts = true := by
  simp only [activeClaims_iff]
  cases hb : s.nodeHeld n ts with
  | false =>
    have := (nodeHeld_iff s n ts).mp hb
    simp only [Bool.false_eq_true, iff_false]
    rintro ⟨r, h1, h2⟩
    exact this r h1 h2
  | true =>
    simp only [iff_true]
    apply Classical.byContradiction
    intro none_
    have := (nodeHeld_iff s n ts).mpr fun r h1 h2 => none_ ⟨r, h1, h2⟩
    rw [hb] at this
    cases this

theorem activeClaims_facts (s : Store) (h : Inv s) (ts : Timestamp) (r : ClaimRow) :
    r ∈ activeClaims s ts ↔
      (facts s).claim r.claim = some ⟨r, .live⟩ ∧ ts < r.expiresAt := by
  have life : lifeOf (s.claimRetired r.claim) = .live ↔ ¬ ClaimGone s r.claim := by
    rw [← not_iff_false (claimRetired_iff s r.claim)]
    cases s.claimRetired r.claim <;> simp [lifeOf]
  rw [activeClaims_iff]
  simp only [facts, Option.map_eq_some_iff, ClaimFact.mk.injEq]
  constructor
  · rintro ⟨h1, h2, h3, h4⟩
    refine ⟨⟨r, ?_, rfl, life.mpr h3⟩, h4⟩
    cases hl : s.leaseOf r.claim with
    | none =>
      have := List.find?_eq_none.mp hl r h1
      simp [h2] at this
    | some old =>
      obtain ⟨h5, h6, h7⟩ := leaseOf_some hl
      rw [lease_row_unique s h old r h5 h1 h6 h7 h2]
  · rintro ⟨⟨old, h1, rfl, h2⟩, h3⟩
    obtain ⟨h5, _, h7⟩ := leaseOf_some h1
    exact ⟨h5, h7, life.mp h2, h3⟩

theorem activeClaims_sorted (s : Store) (h : Reachable s) (ts : Timestamp) :
    (activeClaims s ts).Pairwise fun a b => a.claim.toNat < b.claim.toNat := by
  have inv := reachable_inv s h
  unfold activeClaims
  rw [List.pairwise_reverse, List.pairwise_filter]
  have named : s.claims.Pairwise fun newer older =>
      (newer.status = .leased → newer.claim = newer.eventId) ∧
        (older.status = .leased → older.claim = older.eventId) :=
    List.pairwise_iff_forall_sublist.mpr fun {a b} hab =>
      ⟨inv.claimNamed a (hab.subset (by simp)), inv.claimNamed b (hab.subset (by simp))⟩
  refine ((inv.claimLife.and (rows_sorted s h).claims).and named).imp ?_
  intro newer older p hn ho
  have hn' : newer.status = .leased := by
    simp only [Bool.and_eq_true, beq_iff_eq] at hn
    exact hn.1.1
  have ho' : older.status = .leased := by
    simp only [Bool.and_eq_true, beq_iff_eq] at ho
    exact ho.1.1
  have hne : newer.claim ≠ older.claim := by
    intro eq
    have hret := (p.1.1 eq).2
    have : newer.status = .retired := by
      rw [hret]
      rfl
    rw [hn'] at this
    cases this
  have hlt : older.eventId.toNat ≤ newer.eventId.toNat := p.1.2
  have : older.claim.toNat ≤ newer.claim.toNat := by
    rw [p.2.1 hn', p.2.2 ho']
    exact hlt
  exact Nat.lt_of_le_of_ne this (fun eq => hne (UInt64.toNat_inj.mp eq).symm)

end RevisedAlgebra
