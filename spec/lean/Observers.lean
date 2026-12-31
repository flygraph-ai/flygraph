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
    r.status == .leased && !s.claimRetired r.claim && decide (ts < r.expiresAt) &&
      nodeLive s r.node).reverse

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
      !(doneKinds.any fun k => s.nodeHasKind view.node k) &&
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

theorem reachable_create_named (s : Store) (h : Reachable s) (r : NodeRow) (hr : r ∈ s.nodes)
    (live : r.action.isRetired = false) : r.eventId = r.node := by
  induction h generalizing r with
  | genesis t0 => simp [genesis] at hr
  | step s s' ts op before accepted ih =>
    obtain ⟨hv, rfl⟩ := (step_ok_iff _ _ _ _).mp accepted
    cases hv.rule with
    | createNode key k v _ _ _ =>
      simp [apply, applyNodes] at hr
      rcases hr with rfl | hr
      · rfl
      · exact ih r hr live
    | retireNode n _ =>
      simp [apply, applyNodes] at hr
      rcases hr with rfl | hr
      · simp [NodeAction.isRetired] at live
      · exact ih r hr live
    | _ =>
      simp [apply, applyNodes] at hr
      exact ih r hr live

theorem node_create_unique (s : Store) (h : Reachable s) (r1 r2 : NodeRow)
    (h1 : r1 ∈ s.nodes) (h2 : r2 ∈ s.nodes) (n : NodeId)
    (n1 : r1.node = n) (n2 : r2.node = n)
    (c1 : r1.action.isRetired = false) (c2 : r2.action.isRetired = false) : r1 = r2 := by
  have e1 := reachable_create_named s h r1 h1 c1
  have e2 := reachable_create_named s h r2 h2 c2
  have sorted := (reachable_inv s h).nodeRowsSorted
  rcases pairwise_split sorted h1 h2 with eq | pw | pw
  · exact eq
  · have : r2.eventId.toNat < r1.eventId.toNat := pw
    rw [e1, e2, n1, n2] at this
    exact absurd this (Nat.lt_irrefl _)
  · have : r1.eventId.toNat < r2.eventId.toNat := pw
    rw [e1, e2, n1, n2] at this
    exact absurd this (Nat.lt_irrefl _)

theorem nodeBirthKey_eq_create (s : Store) (h : Reachable s) (r : NodeRow) (hr : r ∈ s.nodes)
    (key : Option String) (ha : r.action = .create key) :
    nodeBirthKey s r.node = key := by
  have hc : r.action.isRetired = false := by simp [ha, NodeAction.isRetired]
  unfold nodeBirthKey
  cases hf : s.nodes.find? (fun q => q.node == r.node &&
      match q.action with | .create _ => true | .retire => false) with
  | none =>
    have := List.find?_eq_none.mp hf r hr
    simp [ha] at this
  | some q =>
    have hq := List.mem_of_find?_eq_some hf
    have hp := List.find?_some hf
    simp only [Bool.and_eq_true, beq_iff_eq] at hp
    have qc : q.action.isRetired = false := by
      cases hqA : q.action with
      | create _ => simp [NodeAction.isRetired]
      | retire => simp [hqA] at hp
    have := node_create_unique s h q r hq hr r.node hp.1 rfl qc hc
    subst this
    simp [ha, NodeAction.key]

theorem keyKnown_step (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (key : String) (hk : keyKnown s.nodes key = true) :
    keyKnown s'.nodes key = true := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  obtain ⟨r, hr, ha⟩ := (keyKnown_iff s.nodes key).mp hk
  refine (keyKnown_iff _ _).mpr ⟨r, ?_, ha⟩
  cases hv.rule with
  | createNode _ _ _ _ _ _ => simp [apply, applyNodes, hr]
  | retireNode _ _ => simp [apply, applyNodes, hr]
  | _ => simp [apply, applyNodes, hr]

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
  simp [readyFiltered, List.mem_filter, Bool.and_eq_true] at hv
  have hb : blockedBy s v.node dependsOn doneKinds = false := by simpa using hv.2.2
  refine ⟨hb, ?_⟩
  intro hex
  have := (blockedBy_iff s v.node dependsOn doneKinds).mpr hex
  simp [hb] at this

theorem readyFiltered_empty_filters (s : Store) (ts : Timestamp) :
    readyFiltered s ts [] [] [] [] [] =
      (ready s ts).filter fun view => !blockedBy s view.node [] [] := by
  simp [readyFiltered, hasAll, hasAny, hasNone]

theorem readyFiltered_iff (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) (v : NodeView) :
    v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf ↔
      v ∈ ready s ts ∧ hasAll v allOf = true ∧ hasAny v anyOf = true ∧
        hasNone v noneOf = true ∧
          (∀ k ∈ doneKinds, s.nodeHasKind v.node k = false) ∧
            ¬ ∃ e ∈ activeEdges s,
              e.src = v.node ∧ (dependsOn = [] ∨ e.kind ∈ dependsOn) ∧
                nodeLive s e.dst = true ∧ ∀ k ∈ doneKinds, s.nodeHasKind e.dst k = false := by
  simp only [readyFiltered, List.mem_filter, Bool.and_eq_true]
  constructor
  · rintro ⟨hr, ⟨⟨⟨⟨ha, hy⟩, hn⟩, hdone⟩, hb⟩⟩
    refine ⟨hr, ha, hy, hn, ?_, ?_⟩
    · intro k hk
      have hfalse : (doneKinds.any fun name => s.nodeHasKind v.node name) = false := by
        simpa using hdone
      have := (List.any_eq_false.mp hfalse) k hk
      simpa using this
    · intro hex
      have := (blockedBy_iff s v.node dependsOn doneKinds).mpr hex
      simp [this] at hb
  · rintro ⟨hr, ha, hy, hn, hnd, hnb⟩
    refine ⟨hr, ⟨⟨⟨⟨ha, hy⟩, hn⟩, ?_⟩, ?_⟩⟩
    · simp only [Bool.not_eq_true']
      exact List.any_eq_false.mpr fun k hk => by simpa using hnd k hk
    · cases hb : blockedBy s v.node dependsOn doneKinds
      · rfl
      · exact absurd ((blockedBy_iff s v.node dependsOn doneKinds).mp hb) hnb

theorem readyFiltered_excludes_doneKinds (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) (v : NodeView)
    (hv : v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf) :
    ∀ k ∈ doneKinds, s.nodeHasKind v.node k = false :=
  ((readyFiltered_iff s ts dependsOn doneKinds allOf anyOf noneOf v).mp hv).2.2.2.2.1

theorem blockedBy_mono_doneKinds (s : Store) (n : NodeId) (dependsOn doneKinds doneKinds' : List KindName)
    (sub : ∀ k ∈ doneKinds, k ∈ doneKinds')
    (hb : blockedBy s n dependsOn doneKinds' = true) :
    blockedBy s n dependsOn doneKinds = true := by
  obtain ⟨e, he, hs, hd, hl, hdone⟩ := (blockedBy_iff s n dependsOn doneKinds').mp hb
  exact (blockedBy_iff s n dependsOn doneKinds).mpr
    ⟨e, he, hs, hd, hl, fun k hk => hdone k (sub k hk)⟩

theorem blockedBy_mono_dependsOn (s : Store) (n : NodeId) (dependsOn dependsOn' doneKinds : List KindName)
    (hne : dependsOn ≠ []) (sub : ∀ k ∈ dependsOn, k ∈ dependsOn')
    (hb : blockedBy s n dependsOn doneKinds = true) :
    blockedBy s n dependsOn' doneKinds = true := by
  obtain ⟨e, he, hs, hd, hl, hdone⟩ := (blockedBy_iff s n dependsOn doneKinds).mp hb
  refine (blockedBy_iff s n dependsOn' doneKinds).mpr ⟨e, he, hs, ?_, hl, hdone⟩
  cases hd with
  | inl hempty => exact absurd hempty hne
  | inr hmem => exact Or.inr (sub e.kind hmem)

theorem readyFiltered_mono (s : Store) (ts : Timestamp)
    (dependsOn dependsOn' doneKinds allOf anyOf noneOf : List KindName)
    (hne : dependsOn ≠ [])
    (depSub : ∀ k ∈ dependsOn, k ∈ dependsOn') :
    ∀ v ∈ readyFiltered s ts dependsOn' doneKinds allOf anyOf noneOf,
      v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf := by
  intro v hv
  obtain ⟨hr, ha, hy, hn, hnd, hnb⟩ :=
    (readyFiltered_iff s ts dependsOn' doneKinds allOf anyOf noneOf v).mp hv
  refine (readyFiltered_iff s ts dependsOn doneKinds allOf anyOf noneOf v).mpr
    ⟨hr, ha, hy, hn, hnd, ?_⟩
  intro hex
  exact hnb ((blockedBy_iff s v.node dependsOn' doneKinds).mp
    (blockedBy_mono_dependsOn s v.node dependsOn dependsOn' doneKinds hne depSub
      ((blockedBy_iff s v.node dependsOn doneKinds).mpr hex)))

theorem unclaimedFiltered_empty (s : Store) (ts : Timestamp) :
    unclaimedFiltered s ts [] [] [] = ready s ts := by
  simp [unclaimedFiltered, hasAll, hasAny, hasNone]

theorem entityType_unknown_of_missing (s : Store) (id : EventId)
    (h : (s.events.any fun e => e.id == id) = false) : entityType s id = .unknown := by
  simp [entityType, h]

theorem event_present_of_range (s : Store) (h : Inv s) (id : EventId)
    (lo : 1 ≤ id.toNat) (hi : id.toNat ≤ s.lastId.toNat) :
    (s.events.any fun e => e.id == id) = true := by
  have hlen := lastId_length s h.dense
  have hmem : id.toNat ∈ List.range' 1 s.events.length := by
    rw [List.mem_range'_1]
    constructor
    · exact lo
    · omega
  have hrev : id.toNat ∈ (s.events.map fun e => e.id.toNat) := by
    have hd := h.dense
    unfold EventsDense at hd
    rw [hd, List.mem_reverse]
    exact hmem
  obtain ⟨e, he, hid⟩ := List.mem_map.mp hrev
  have : e.id = id := UInt64.toNat_inj.mp hid
  exact List.any_eq_true.mpr ⟨e, he, by simp [this]⟩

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

theorem entityType_in_range (s : Store) (h : Inv s) (id : EventId)
    (lo : 1 ≤ id.toNat) (hi : id.toNat ≤ s.lastId.toNat) :
    entityType s id ≠ .unknown := by
  intro hu
  have := (entityType_unknown_iff s id).mp hu
  have hp := event_present_of_range s h id lo hi
  simp [hp] at this

theorem entityType_node_live (s : Store) (id : EventId) (h : entityType s id = .node) :
    s.nodeKnown id = true ∧ s.nodeRetired id = false := by
  unfold entityType at h
  split at h
  · cases h
  · split at h
    · cases h
    · cases hf : s.kinds.find? (fun r => r.eventId == id) with
      | some r =>
        simp [hf] at h
        split at h
        · split at h <;> cases h
        · cases h
      | none =>
        simp [hf] at h
        split at h
        · split at h
          · cases h
          · rename_i hlisted hret
            have hn : s.nodeKnown id = true := by
              obtain ⟨row, hrow, hnode⟩ := hlisted
              exact List.any_eq_true.mpr ⟨row, hrow, by simp [hnode]⟩
            exact ⟨hn, Bool.eq_false_iff.mpr hret⟩
        · split at h
          · split at h <;> cases h
          · split at h
            · split at h <;> cases h
            · cases h

theorem entityType_retired_node (s : Store) (id : EventId) (h : entityType s id = .retiredNode) :
    s.nodeRetired id = true := by
  unfold entityType at h
  split at h
  · cases h
  · split at h
    · cases h
    · cases hf : s.kinds.find? (fun r => r.eventId == id) with
      | some r =>
        simp [hf] at h
        split at h
        · split at h <;> cases h
        · cases h
      | none =>
        simp [hf] at h
        split at h
        · split at h
          · rename_i hr
            simpa using hr
          · cases h
        · split at h
          · split at h <;> cases h
          · split at h
            · split at h <;> cases h
            · cases h

theorem entityType_edge_live (s : Store) (id : EventId) (h : entityType s id = .edge) :
    s.edgeKnown id = true ∧ s.edgeRetired id = false := by
  unfold entityType at h
  split at h
  · cases h
  · split at h
    · cases h
    · cases hf : s.kinds.find? (fun r => r.eventId == id) with
      | some r =>
        simp [hf] at h
        split at h
        · split at h <;> cases h
        · cases h
      | none =>
        simp [hf] at h
        split at h
        · split at h <;> cases h
        · split at h
          · split at h
            · cases h
            · rename_i hlisted hret
              have hk : s.edgeKnown id = true := by
                obtain ⟨row, hrow, hedge⟩ := hlisted
                exact List.any_eq_true.mpr ⟨row, hrow, by simp [hedge]⟩
              exact ⟨hk, Bool.eq_false_iff.mpr hret⟩
          · split at h
            · split at h <;> cases h
            · cases h

theorem entityType_claim_live (s : Store) (id : EventId) (h : entityType s id = .claim) :
    s.claimKnown id = true ∧ s.claimRetired id = false := by
  unfold entityType at h
  split at h
  · cases h
  · split at h
    · cases h
    · cases hf : s.kinds.find? (fun r => r.eventId == id) with
      | some r =>
        simp [hf] at h
        split at h
        · split at h <;> cases h
        · cases h
      | none =>
        simp [hf] at h
        split at h
        · split at h <;> cases h
        · split at h
          · split at h <;> cases h
          · split at h
            · split at h
              · cases h
              · rename_i hlisted hret
                have hk : s.claimKnown id = true := by
                  obtain ⟨row, hrow, hclaim⟩ := hlisted
                  exact List.any_eq_true.mpr ⟨row, hrow, by simp [hclaim]⟩
                exact ⟨hk, Bool.eq_false_iff.mpr hret⟩
            · cases h

theorem event_range_of_present (s : Store) (h : Inv s) (id : EventId)
    (hp : (s.events.any fun e => e.id == id) = true) :
    1 ≤ id.toNat ∧ id.toNat ≤ s.lastId.toNat := by
  obtain ⟨e, he, hid⟩ := List.any_eq_true.mp hp
  have : e.id = id := by simpa using hid
  simpa [this] using event_id_bound s h e he

theorem entityType_known_iff_range (s : Store) (h : Inv s) (id : EventId) :
    entityType s id ≠ .unknown ↔ 1 ≤ id.toNat ∧ id.toNat ≤ s.lastId.toNat := by
  constructor
  · intro hne
    have hp : (s.events.any fun e => e.id == id) = true := by
      cases he : s.events.any fun e => e.id == id
      · exact absurd ((entityType_unknown_iff s id).mpr he) hne
      · rfl
    exact event_range_of_present s h id hp
  · rintro ⟨lo, hi⟩
    exact entityType_in_range s h id lo hi

theorem kinds_apart (s : Store) (h : Reachable s) :
    (∀ a ∈ s.kinds, ∀ b ∈ s.nodes, a.eventId ≠ b.eventId) ∧
      (∀ a ∈ s.kinds, ∀ b ∈ s.edges, a.eventId ≠ b.eventId) ∧
        (∀ a ∈ s.kinds, ∀ b ∈ s.claims, a.eventId ≠ b.eventId) := by
  induction h with
  | genesis t0 => simp [genesis]
  | step s s' ts op before accepted ih =>
    have inv := reachable_inv s before
    have room := ((step_ok_iff s s' ts op).mp accepted).1.idFree
    have next := nextId_toNat s room
    have old : ∀ id : EventId, id.toNat ≤ s.lastId.toNat → s.lastId + 1 ≠ id := by
      rintro id low rfl
      omega
    have kI := fun r hr => old _ (inv.kindIds r hr).2
    have nI := fun r hr => old _ (inv.nodeIds r hr).2
    have eI := fun r hr => old _ (inv.edgeIds r hr).2
    have cI := fun r hr => old _ (inv.claimIds r hr).2
    obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp accepted
    cases hv.rule with
    | addKind k _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        rcases ha with rfl | ha
        · exact nI b hb
        · exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        rcases ha with rfl | ha
        · exact eI b hb
        · exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        rcases ha with rfl | ha
        · exact cI b hb
        · exact ih.2.2 a ha b hb
    | retireKind k _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        rcases ha with rfl | ha
        · exact nI b hb
        · exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        rcases ha with rfl | ha
        · exact eI b hb
        · exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        rcases ha with rfl | ha
        · exact cI b hb
        · exact ih.2.2 a ha b hb
    | createNode _ _ _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | setNodeKind _ _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | unsetNodeKind _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | retireNode _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | createEdge _ _ _ _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | labelEdge e k _ _ _ ends _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges, ends] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | retireEdge e listed _ =>
      obtain ⟨_, _, ends⟩ := edgeEndpoints_of_listed listed
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges, ends] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        exact ih.2.2 a ha b hb
    | acquireClaim _ _ _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.2.2 a ha b hb
    | retireClaim c old lease _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims, lease] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · exact ih.2.2 a ha b hb
    | transferClaim o holder x old lease _ _ _ _ =>
      refine ⟨?_, ?_, ?_⟩
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyNodes] at hb
        exact ih.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyEdges] at hb
        exact ih.2.1 a ha b hb
      · intro a ha b hb
        simp [apply, applyKinds] at ha
        simp [apply, applyClaims, lease] at hb
        rcases hb with rfl | hb
        · exact (kI a ha).symm
        · rcases hb with rfl | hb
          · exact (kI a ha).symm
          · exact ih.2.2 a ha b hb

theorem entityType_genesis_iff (s : Store) (id : EventId) :
    entityType s id = .genesis ↔
      (s.events.any fun e => e.id == id) = true ∧ id = 1 := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : id = 1
      · exact hid
      · have hne : (id == 1) = false := beq_eq_false_iff_ne.mpr hid
        simp [entityType, hp, hne] at h
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          simp [hf] at h
          split at h
          · split at h <;> cases h
          · split at h
            · split at h <;> cases h
            · split at h
              · split at h <;> cases h
              · cases h
  · rintro ⟨hp, hid⟩
    subst hid
    simp [entityType, hp]

theorem entityType_vocab_iff (s : Store) (id : EventId) :
    entityType s id = .vocab ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        ∃ r, s.kinds.find? (fun q => q.eventId == id) = some r ∧
          r.action = .add ∧ kindRetired s.kinds r.kind = false := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | none =>
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h <;> cases h
          · split at h
            · split at h <;> cases h
            · split at h
              · split at h <;> cases h
              · cases h
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind
            · exact ⟨r, rfl, ha, hr⟩
            · simp [ha, hr] at h
          · simp [ha] at h
  · rintro ⟨hp, hne, r, hf, ha, hr⟩
    simp [entityType, hp, hne, hf, ha, hr]

theorem entityType_retired_vocab_iff (s : Store) (id : EventId) :
    entityType s id = .retiredVocab ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        ∃ r, s.kinds.find? (fun q => q.eventId == id) = some r ∧
          r.action = .add ∧ kindRetired s.kinds r.kind = true := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | none =>
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h <;> cases h
          · split at h
            · split at h <;> cases h
            · split at h
              · split at h <;> cases h
              · cases h
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind
            · simp [ha, hr] at h
            · exact ⟨r, rfl, ha, hr⟩
          · simp [ha] at h
  · rintro ⟨hp, hne, r, hf, ha, hr⟩
    simp [entityType, hp, hne, hf, ha, hr]

theorem entityType_node_iff (s : Store) (id : EventId) :
    entityType s id = .node ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        s.kinds.find? (fun r => r.eventId == id) = none ∧
          s.nodeKnown id = true ∧ s.nodeRetired id = false := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          refine ⟨rfl, ?_⟩
          simp [entityType, hp, hne, hf] at h
          split at h
          · rename_i hlisted
            split at h
            · cases h
            · rename_i hret
              have hn : s.nodeKnown id = true := by
                obtain ⟨row, hrow, hnode⟩ := hlisted
                exact List.any_eq_true.mpr ⟨row, hrow, by simp [hnode]⟩
              exact ⟨hn, Bool.eq_false_iff.mpr hret⟩
          · split at h
            · split at h <;> cases h
            · split at h
              · split at h <;> cases h
              · cases h
  · rintro ⟨hp, hne, hf, hn, hr⟩
    have hlisted : (s.nodes.any fun r => r.node == id) = true := hn
    simp [entityType, hp, hne, hf, hlisted, hr]

theorem entityType_retired_node_iff (s : Store) (id : EventId) :
    entityType s id = .retiredNode ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        s.kinds.find? (fun r => r.eventId == id) = none ∧ s.nodeRetired id = true := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          refine ⟨rfl, ?_⟩
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h
            · assumption
            · cases h
          · split at h
            · split at h <;> cases h
            · split at h
              · split at h <;> cases h
              · cases h
  · rintro ⟨hp, hne, hf, hr⟩
    have hlisted : (s.nodes.any fun r => r.node == id) = true := by
      obtain ⟨row, hrow, hnode, _⟩ := (nodeRetired_iff s id).mp hr
      exact List.any_eq_true.mpr ⟨row, hrow, by simp [hnode]⟩
    simp [entityType, hp, hne, hf, hlisted, hr]

theorem entityType_edge_iff (s : Store) (id : EventId) :
    entityType s id = .edge ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        s.kinds.find? (fun r => r.eventId == id) = none ∧
          (s.nodes.any fun r => r.node == id) = false ∧
            s.edgeKnown id = true ∧ s.edgeRetired id = false := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          refine ⟨rfl, ?_⟩
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h <;> cases h
          · rename_i hnodes
            have hnf : (s.nodes.any fun r => r.node == id) = false := by
              cases hany : s.nodes.any fun r => r.node == id
              · rfl
              · obtain ⟨row, hrow, hnode⟩ := List.any_eq_true.mp hany
                exact absurd ⟨row, hrow, by simpa using hnode⟩ hnodes
            refine ⟨hnf, ?_⟩
            split at h
            · rename_i hlisted
              split at h
              · cases h
              · rename_i hret
                have hk : s.edgeKnown id = true := by
                  obtain ⟨row, hrow, hedge⟩ := hlisted
                  exact List.any_eq_true.mpr ⟨row, hrow, by simp [hedge]⟩
                exact ⟨hk, Bool.eq_false_iff.mpr hret⟩
            · split at h
              · split at h <;> cases h
              · cases h
  · rintro ⟨hp, hne, hf, hnodes, hk, hr⟩
    have hlisted : (s.edges.any fun r => r.edge == id) = true := hk
    simp [entityType, hp, hne, hf, hnodes, hlisted, hr]

theorem entityType_retired_edge_iff (s : Store) (id : EventId) :
    entityType s id = .retiredEdge ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        s.kinds.find? (fun r => r.eventId == id) = none ∧
          (s.nodes.any fun r => r.node == id) = false ∧ s.edgeRetired id = true := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          refine ⟨rfl, ?_⟩
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h <;> cases h
          · rename_i hnodes
            have hnf : (s.nodes.any fun r => r.node == id) = false := by
              cases hany : s.nodes.any fun r => r.node == id
              · rfl
              · obtain ⟨row, hrow, hnode⟩ := List.any_eq_true.mp hany
                exact absurd ⟨row, hrow, by simpa using hnode⟩ hnodes
            refine ⟨hnf, ?_⟩
            split at h
            · split at h
              · assumption
              · cases h
            · split at h
              · split at h <;> cases h
              · cases h
  · rintro ⟨hp, hne, hf, hnodes, hr⟩
    have hlisted : (s.edges.any fun r => r.edge == id) = true := by
      obtain ⟨row, hrow, hedge, _⟩ := (edgeRetired_iff s id).mp hr
      exact List.any_eq_true.mpr ⟨row, hrow, by simp [hedge]⟩
    simp [entityType, hp, hne, hf, hnodes, hlisted, hr]

theorem entityType_claim_iff (s : Store) (id : EventId) :
    entityType s id = .claim ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        s.kinds.find? (fun r => r.eventId == id) = none ∧
          (s.nodes.any fun r => r.node == id) = false ∧
            (s.edges.any fun r => r.edge == id) = false ∧
              s.claimKnown id = true ∧ s.claimRetired id = false := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          refine ⟨rfl, ?_⟩
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h <;> cases h
          · rename_i hnodes
            have hnf : (s.nodes.any fun r => r.node == id) = false := by
              cases hany : s.nodes.any fun r => r.node == id
              · rfl
              · obtain ⟨row, hrow, hnode⟩ := List.any_eq_true.mp hany
                exact absurd ⟨row, hrow, by simpa using hnode⟩ hnodes
            refine ⟨hnf, ?_⟩
            split at h
            · split at h <;> cases h
            · rename_i hedges
              have hef : (s.edges.any fun r => r.edge == id) = false := by
                cases hany : s.edges.any fun r => r.edge == id
                · rfl
                · obtain ⟨row, hrow, hedge⟩ := List.any_eq_true.mp hany
                  exact absurd ⟨row, hrow, by simpa using hedge⟩ hedges
              refine ⟨hef, ?_⟩
              split at h
              · rename_i hlisted
                split at h
                · cases h
                · rename_i hret
                  have hk : s.claimKnown id = true := by
                    obtain ⟨row, hrow, hclaim⟩ := hlisted
                    exact List.any_eq_true.mpr ⟨row, hrow, by simp [hclaim]⟩
                  exact ⟨hk, Bool.eq_false_iff.mpr hret⟩
              · cases h
  · rintro ⟨hp, hne, hf, hnodes, hedges, hk, hr⟩
    have hlisted : (s.claims.any fun r => r.claim == id) = true := hk
    simp [entityType, hp, hne, hf, hnodes, hedges, hlisted, hr]

theorem entityType_retired_claim_iff (s : Store) (id : EventId) :
    entityType s id = .retiredClaim ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        s.kinds.find? (fun r => r.eventId == id) = none ∧
          (s.nodes.any fun r => r.node == id) = false ∧
            (s.edges.any fun r => r.edge == id) = false ∧ s.claimRetired id = true := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · cases hr : kindRetired s.kinds r.kind <;> simp [ha, hr] at h <;> cases h
          · simp [ha] at h
        | none =>
          refine ⟨rfl, ?_⟩
          simp [entityType, hp, hne, hf] at h
          split at h
          · split at h <;> cases h
          · rename_i hnodes
            have hnf : (s.nodes.any fun r => r.node == id) = false := by
              cases hany : s.nodes.any fun r => r.node == id
              · rfl
              · obtain ⟨row, hrow, hnode⟩ := List.any_eq_true.mp hany
                exact absurd ⟨row, hrow, by simpa using hnode⟩ hnodes
            refine ⟨hnf, ?_⟩
            split at h
            · split at h <;> cases h
            · rename_i hedges
              have hef : (s.edges.any fun r => r.edge == id) = false := by
                cases hany : s.edges.any fun r => r.edge == id
                · rfl
                · obtain ⟨row, hrow, hedge⟩ := List.any_eq_true.mp hany
                  exact absurd ⟨row, hrow, by simpa using hedge⟩ hedges
              refine ⟨hef, ?_⟩
              split at h
              · split at h
                · assumption
                · cases h
              · cases h
  · rintro ⟨hp, hne, hf, hnodes, hedges, hr⟩
    have hlisted : (s.claims.any fun r => r.claim == id) = true := by
      obtain ⟨row, hrow, hclaim, _⟩ := (claimRetired_iff s id).mp hr
      exact List.any_eq_true.mpr ⟨row, hrow, by simp [hclaim]⟩
    simp [entityType, hp, hne, hf, hnodes, hedges, hlisted, hr]

theorem entityType_event_iff (s : Store) (id : EventId) :
    entityType s id = .event ↔
      (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false ∧
        ((∃ r, s.kinds.find? (fun q => q.eventId == id) = some r ∧ r.action ≠ .add) ∨
          (s.kinds.find? (fun q => q.eventId == id) = none ∧
            (s.nodes.any fun r => r.node == id) = false ∧
              (s.edges.any fun r => r.edge == id) = false ∧
                (s.claims.any fun r => r.claim == id) = false)) := by
  constructor
  · intro h
    cases hp : s.events.any fun e => e.id == id
    · simp [entityType, hp] at h
    · refine ⟨rfl, ?_⟩
      by_cases hid : (id == 1) = true
      · simp [entityType, hp, hid] at h
      · have hne : (id == 1) = false := Bool.eq_false_iff.mpr hid
        refine ⟨hne, ?_⟩
        cases hf : s.kinds.find? (fun r => r.eventId == id) with
        | some r =>
          simp [entityType, hp, hne, hf] at h
          cases ha : r.action
          · simp [ha] at h
            split at h <;> cases h
          · exact Or.inl ⟨r, rfl, by simp [ha]⟩
        | none =>
          refine Or.inr ⟨rfl, ?_⟩
          cases hn : s.nodes.any fun r => r.node == id
          · refine ⟨rfl, ?_⟩
            cases hedg : s.edges.any fun r => r.edge == id
            · refine ⟨rfl, ?_⟩
              cases hc : s.claims.any fun r => r.claim == id
              · rfl
              · simp [entityType, hp, hne, hf, hn, hedg, hc] at h
                split at h <;> cases h
            · simp [entityType, hp, hne, hf, hn, hedg] at h
              split at h <;> cases h
          · simp [entityType, hp, hne, hf, hn] at h
            split at h <;> cases h
  · rintro ⟨hp, hne, hrest⟩
    cases hrest with
    | inl hex =>
      obtain ⟨r, hf, ha⟩ := hex
      cases hact : r.action
      · exact absurd hact ha
      · simp [entityType, hp, hne, hf, hact]
    | inr hnone =>
      obtain ⟨hf, hnodes, hedges, hclaims⟩ := hnone
      simp [entityType, hp, hne, hf, hnodes, hedges, hclaims]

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
    r ∈ activeClaims s ts ↔ LiveLease s ts r ∧ nodeLive s r.node = true := by
  simp only [activeClaims, List.mem_reverse, List.mem_filter, Bool.and_eq_true, beq_iff_eq,
    Bool.not_eq_true', decide_eq_true_eq, LiveLease, nodeLive,
    not_iff_false (claimRetired_iff s r.claim)]
  constructor
  · rintro ⟨h1, ⟨⟨h2, h3⟩, h4⟩, h5⟩; exact ⟨⟨h1, h2, h3, h4⟩, h5⟩
  · rintro ⟨⟨h1, h2, h3, h4⟩, h5⟩; exact ⟨h1, ⟨⟨h2, h3⟩, h4⟩, h5⟩

theorem activeClaims_unique (s : Store) (h : Inv s) (ts : Timestamp) (now : s.lastTime ≤ ts)
    (a b : ClaimRow) (ha : a ∈ activeClaims s ts) (hb : b ∈ activeClaims s ts)
    (same : a.node = b.node) : a = b :=
  one_live_lease_per_node s h ts now a b ((activeClaims_iff s ts a).mp ha).1
    ((activeClaims_iff s ts b).mp hb).1 same

theorem activeClaims_retired_node (s : Store) (ts : Timestamp) (n : NodeId)
    (h : nodeLive s n = false) : ∀ r ∈ activeClaims s ts, r.node ≠ n := by
  intro r hr eq
  have hlive := ((activeClaims_iff s ts r).mp hr).2
  simp [eq, h] at hlive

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

theorem nodeByKey_iff (s : Store) (h : Reachable s) (key : String) (v : NodeView) :
    nodeByKey s key = some v ↔ v ∈ activeNodes s ∧ v.key = some key := by
  have inv := reachable_inv s h
  constructor
  · intro hb
    unfold nodeByKey at hb
    cases hf : s.nodes.find? (fun r => r.action == .create (some key)) with
    | none => simp [hf] at hb
    | some r =>
      by_cases hlive : s.nodeLive r.node = true
      · simp [hf, hlive] at hb
        have hv := (nodeView_some s r.node v).mp hb
        have hr := List.mem_of_find?_eq_some hf
        have ha : r.action = .create (some key) := by
          simpa using List.find?_some hf
        have hkey : nodeBirthKey s r.node = some key :=
          nodeBirthKey_eq_create s h r hr (some key) ha
        refine ⟨(activeNodes_iff s inv v).mpr ⟨?_, ?_, ?_⟩, ?_⟩
        · simpa [hv.1] using hlive
        · simpa [hv.1] using hv.2.2.1
        · simpa [hv.1] using hv.2.2.2
        · exact (hv.2.2.1.trans (by simp [hv.1])).trans hkey
      · simp [hf, hlive] at hb
  · rintro ⟨hv, hk⟩
    obtain ⟨hlive, hbirth, hkinds⟩ := (activeNodes_iff s inv v).mp hv
    have hknown : s.nodeKnown v.node = true := by
      simp [State.nodeLive, Bool.and_eq_true] at hlive
      exact hlive.1
    obtain ⟨r, hr, hn, _, hne⟩ :=
      node_id_is_event_id s inv v.node ((nodeKnown_iff s v.node).mp hknown)
    have ha : ∃ k, r.action = .create k := by
      cases hact : r.action with
      | create k => exact ⟨k, rfl⟩
      | retire => exact absurd hact hne
    obtain ⟨k, hact⟩ := ha
    have hbk : nodeBirthKey s r.node = k := nodeBirthKey_eq_create s h r hr k hact
    have : k = some key := by
      rw [hn] at hbk
      exact hbk.symm.trans (hbirth.symm.trans hk)
    subst this
    unfold nodeByKey
    cases hf : s.nodes.find? (fun q => q.action == .create (some key)) with
    | none =>
      have := List.find?_eq_none.mp hf r hr
      simp [hact] at this
    | some q =>
      have hq := List.mem_of_find?_eq_some hf
      have hqa : q.action = .create (some key) := by simpa using List.find?_some hf
      have qn : q.node = v.node :=
        nodeByKey_unique s inv key q.node v.node
          ⟨q, hq, hqa, rfl⟩ ⟨r, hr, by simp [hact], hn⟩
      have hqlive : s.nodeLive q.node = true := by simpa [qn] using hlive
      simp [hf, hqlive]
      exact (nodeView_some s q.node v).mpr ⟨qn.symm, by simpa [qn] using hlive,
        by simp [qn, hbirth], by simpa [qn] using hkinds⟩

theorem key_permanent (s s' : Store) (h : Reachable s) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (key : String) (v : NodeView)
    (hb : nodeByKey s key = some v) :
    keyKnown s.nodes key = true ∧ keyKnown s'.nodes key = true ∧
      (∀ w, nodeByKey s' key = some w → w.node = v.node) := by
  have inv := reachable_inv s h
  have hv := (nodeByKey_iff s h key v).mp hb
  have hknown : s.nodeKnown v.node = true := by
    have := ((activeNodes_iff s inv v).mp hv.1).1
    simp [State.nodeLive, Bool.and_eq_true] at this
    exact this.1
  obtain ⟨r, hr, hn, _, hne⟩ :=
    node_id_is_event_id s inv v.node ((nodeKnown_iff s v.node).mp hknown)
  have ha : r.action = .create (some key) := by
    cases hact : r.action with
    | create k =>
      have hbk := nodeBirthKey_eq_create s h r hr k hact
      have hvk := ((activeNodes_iff s inv v).mp hv.1).2.1
      have : k = some key := by
        rw [hn] at hbk
        exact hbk.symm.trans (hvk.symm.trans hv.2)
      simp [this]
    | retire => exact absurd hact hne
  have hk : keyKnown s.nodes key = true := (keyKnown_iff _ _).mpr ⟨r, hr, ha⟩
  refine ⟨hk, keyKnown_step s s' ts op hs key hk, ?_⟩
  intro w hw
  have hs' : Reachable s' := Reachable.step s s' ts op h hs
  have hw' := (nodeByKey_iff s' hs' key w).mp hw
  have inv' := reachable_inv s' hs'
  have hwk : s'.nodeKnown w.node = true := by
    have := ((activeNodes_iff s' inv' w).mp hw'.1).1
    simp [State.nodeLive, Bool.and_eq_true] at this
    exact this.1
  obtain ⟨q, hq, qn, _, qne⟩ :=
    node_id_is_event_id s' inv' w.node ((nodeKnown_iff s' w.node).mp hwk)
  have qa : q.action = .create (some key) := by
    cases hact : q.action with
    | create k =>
      have hbk := nodeBirthKey_eq_create s' hs' q hq k hact
      have hwkkey := ((activeNodes_iff s' inv' w).mp hw'.1).2.1
      have : k = some key := by
        rw [qn] at hbk
        exact hbk.symm.trans (hwkkey.symm.trans hw'.2)
      simp [this]
    | retire => exact absurd hact qne
  obtain ⟨hvld, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hvld.rule with
  | createNode optKey k val _ keyFresh _ =>
    simp [apply, applyNodes] at hq
    rcases hq with rfl | hq
    · have : optKey = some key := by
        simpa using qa
      exact absurd ((keyKnown_iff s.nodes key).mp hk) (keyFresh key this)
    · exact nodeByKey_unique s inv key w.node v.node ⟨q, hq, qa, qn⟩ ⟨r, hr, ha, hn⟩
  | retireNode n _ =>
    simp [apply, applyNodes] at hq
    rcases hq with rfl | hq
    · cases qa
    · exact nodeByKey_unique s inv key w.node v.node ⟨q, hq, qa, qn⟩ ⟨r, hr, ha, hn⟩
  | _ =>
    simp [apply, applyNodes] at hq
    exact nodeByKey_unique s inv key w.node v.node ⟨q, hq, qa, qn⟩ ⟨r, hr, ha, hn⟩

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

theorem edge_latest_linked_of_live (s : Store) (e : EdgeId)
    (listed : EdgeListed s e) (open_ : s.edgeRetired e = false) :
    ∃ r, s.edges.find? (fun q => q.edge == e) = some r ∧
      r.edge = e ∧ ∃ k, r.entry = .linked k := by
  cases hf : s.edges.find? (fun q => q.edge == e) with
  | none =>
    obtain ⟨r, hr, he⟩ := listed
    have := List.find?_eq_none.mp hf r hr
    simp [he] at this
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have he : r.edge = e := by simpa using List.find?_some hf
    cases hentry : r.entry with
    | retired =>
      have : s.edgeRetired e = true :=
        List.any_eq_true.mpr ⟨r, hr, by simp [he, hentry, EdgeEntry.isRetired]⟩
      simp [open_] at this
    | linked k =>
      exact ⟨r, rfl, he, k, hentry⟩

theorem activeEdges_complete (s : Store) (h : Inv s) (row : EdgeRow KindName)
    (hr : row ∈ s.edges) :
    (∃ v ∈ activeEdges s, v.edge = row.edge ∧ v.src = row.src ∧ v.dst = row.dst) ↔
      s.edgeRetired row.edge = false ∧ nodeLive s row.src = true ∧
        nodeLive s row.dst = true := by
  constructor
  · rintro ⟨v, hv, h1, h2, h3⟩
    have := (activeEdges_iff s h v).mp hv
    rw [h1, h2, h3] at this
    exact ⟨this.1, this.2.1, this.2.2.1⟩
  · rintro ⟨hg, ha, hb⟩
    have listed : EdgeListed s row.edge := ⟨row, hr, rfl⟩
    obtain ⟨r, hf, he, k, hk⟩ := edge_latest_linked_of_live s row.edge listed hg
    have ends := edge_endpoints_fixed s h r row (List.mem_of_find?_eq_some hf) hr he
    refine ⟨⟨row.edge, row.src, row.dst, k⟩, ?_, rfl, rfl, rfl⟩
    exact (activeEdges_iff s h _).mpr
      ⟨hg, ha, hb, r, hf, ends.1, ends.2, hk⟩

theorem activeEdges_facts (s : Store) (h : Inv s) (e : EdgeId) (a b : NodeId) :
    (∃ v ∈ activeEdges s, v.edge = e ∧ v.src = a ∧ v.dst = b) ↔
      (∃ k, (facts s).edge e = some ⟨a, b, k, .live⟩) ∧
        (facts s).node a = some .live ∧ (facts s).node b = some .live := by
  have node (n : NodeId) : (facts s).node n = some .live ↔ nodeLive s n = true := by
    rw [← activeNodes_facts s h, activeNodes_complete s h]
    simp [nodeLive]
  have life : lifeOf (s.edgeRetired e) = .live ↔ s.edgeRetired e = false := by
    cases s.edgeRetired e <;> simp [lifeOf]
  rw [node, node]
  constructor
  · rintro ⟨v, hv, rfl, rfl, rfl⟩
    obtain ⟨hg, ha, hb, r, hf, hs, hd, hk⟩ := (activeEdges_iff s h v).mp hv
    refine ⟨⟨v.kind, ?_⟩, ha, hb⟩
    have hkind : edgeKindOf s v.edge = v.kind := by
      unfold edgeKindOf State.currentEdgeKind
      simp [hf, hk, hg]
    simp [facts, hf, hs, hd, hkind, life.mpr hg]
  · rintro ⟨⟨k, hf⟩, ha, hb⟩
    simp only [facts, Option.map_eq_some_iff, EdgeFact.mk.injEq] at hf
    obtain ⟨r, hr, rfl, rfl, _, hl⟩ := hf
    have he : r.edge = e := by simpa using List.find?_some hr
    have hm := List.mem_of_find?_eq_some hr
    subst he
    exact (activeEdges_complete s h r hm).mpr ⟨life.mp hl, ha, hb⟩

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
  rcases one hn.1.1.1 ho.1.1.1 same.symm with gone | past
  · exact ho.1.1.2 gone
  · exact absurd ho.1.2 (Int.not_lt.mpr (Int.le_trans past now))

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
    (∃ r ∈ activeClaims s ts, r.node = n) ↔
      s.nodeHeld n ts = true ∧ nodeLive s n = true := by
  constructor
  · rintro ⟨r, hr, hn⟩
    have h := (activeClaims_iff s ts r).mp hr
    constructor
    · cases hb : s.nodeHeld n ts with
      | false =>
        exact absurd hn ((nodeHeld_iff s n ts).mp hb r h.1)
      | true =>
        rfl
    · simpa [hn] using h.2
  · rintro ⟨hheld, hlive⟩
    apply Classical.byContradiction
    intro none_
    have hfree : ∀ r, LiveLease s ts r → r.node ≠ n := by
      intro r hr hn
      exact none_ ⟨r, (activeClaims_iff s ts r).mpr ⟨hr, by simpa [hn] using hlive⟩, hn⟩
    have := (nodeHeld_iff s n ts).mpr hfree
    simp [hheld] at this

theorem activeClaims_facts (s : Store) (h : Inv s) (ts : Timestamp) (r : ClaimRow) :
    r ∈ activeClaims s ts ↔
      (facts s).claim r.claim = some ⟨r, .live⟩ ∧ ts < r.expiresAt ∧
        nodeLive s r.node = true := by
  have life : lifeOf (s.claimRetired r.claim) = .live ↔ ¬ ClaimGone s r.claim := by
    rw [← not_iff_false (claimRetired_iff s r.claim)]
    cases s.claimRetired r.claim <;> simp [lifeOf]
  rw [activeClaims_iff]
  simp only [facts, Option.map_eq_some_iff, ClaimFact.mk.injEq]
  constructor
  · rintro ⟨⟨h1, h2, h3, h4⟩, h5⟩
    refine ⟨⟨r, ?_, rfl, life.mpr h3⟩, h4, h5⟩
    cases hl : s.leaseOf r.claim with
    | none =>
      have := List.find?_eq_none.mp hl r h1
      simp [h2] at this
    | some old =>
      obtain ⟨h6, h7, h8⟩ := leaseOf_some hl
      rw [lease_row_unique s h old r h6 h1 h7 h8 h2]
  · rintro ⟨⟨old, h1, rfl, h2⟩, h3, h4⟩
    obtain ⟨h5, _, h7⟩ := leaseOf_some h1
    exact ⟨⟨h5, h7, life.mp h2, h3⟩, h4⟩

theorem kinds_find_none_of_node (s : Store) (h : Reachable s) (id : EventId)
    (listed : NodeListed s id) :
    s.kinds.find? (fun r => r.eventId == id) = none := by
  cases hf : s.kinds.find? (fun r => r.eventId == id) with
  | none => rfl
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have he : r.eventId = id := by simpa using List.find?_some hf
    obtain ⟨b, hb, _, hev, _⟩ := node_id_is_event_id s (reachable_inv s h) id listed
    exact absurd (he.trans hev.symm) ((kinds_apart s h).1 r hr b hb)

theorem kinds_find_none_of_edge (s : Store) (h : Reachable s) (id : EventId)
    (listed : EdgeListed s id) :
    s.kinds.find? (fun r => r.eventId == id) = none := by
  cases hf : s.kinds.find? (fun r => r.eventId == id) with
  | none => rfl
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have he : r.eventId = id := by simpa using List.find?_some hf
    obtain ⟨b, hb, _, hev, _⟩ := edge_id_is_event_id s (reachable_inv s h) id listed
    exact absurd (he.trans hev.symm) ((kinds_apart s h).2.1 r hr b hb)

theorem kinds_find_none_of_claim (s : Store) (h : Reachable s) (id : EventId)
    (listed : ClaimListed s id) :
    s.kinds.find? (fun r => r.eventId == id) = none := by
  cases hf : s.kinds.find? (fun r => r.eventId == id) with
  | none => rfl
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have he : r.eventId = id := by simpa using List.find?_some hf
    obtain ⟨b, hb, _, hev, _⟩ := claim_id_is_event_id s (reachable_inv s h) id listed
    exact absurd (he.trans hev.symm) ((kinds_apart s h).2.2 r hr b hb)

theorem nodes_any_false_of_edge (s : Store) (h : Reachable s) (id : EventId)
    (listed : EdgeListed s id) : (s.nodes.any fun r => r.node == id) = false := by
  cases hany : s.nodes.any fun r => r.node == id
  · rfl
  · obtain ⟨row, hrow, hnode⟩ := List.any_eq_true.mp hany
    exact absurd ⟨⟨row, hrow, by simpa using hnode⟩, listed⟩ (id_names_one_entity s h id).1

theorem nodes_any_false_of_claim (s : Store) (h : Reachable s) (id : EventId)
    (listed : ClaimListed s id) : (s.nodes.any fun r => r.node == id) = false := by
  cases hany : s.nodes.any fun r => r.node == id
  · rfl
  · obtain ⟨row, hrow, hnode⟩ := List.any_eq_true.mp hany
    exact absurd ⟨⟨row, hrow, by simpa using hnode⟩, listed⟩ (id_names_one_entity s h id).2.1

theorem edges_any_false_of_claim (s : Store) (h : Reachable s) (id : EventId)
    (listed : ClaimListed s id) : (s.edges.any fun r => r.edge == id) = false := by
  cases hany : s.edges.any fun r => r.edge == id
  · rfl
  · obtain ⟨row, hrow, hedge⟩ := List.any_eq_true.mp hany
    exact absurd ⟨⟨row, hrow, by simpa using hedge⟩, listed⟩ (id_names_one_entity s h id).2.2

theorem listed_event_bounds (s : Store) (h : Reachable s) (id : EventId)
    (lo : 1 < id.toNat) (hi : id.toNat ≤ s.lastId.toNat) :
    (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false := by
  have inv := reachable_inv s h
  refine ⟨event_present_of_range s inv id (by omega) hi, ?_⟩
  apply beq_eq_false_iff_ne.mpr
  intro eq
  subst eq
  have : (1 : UInt64).toNat = 1 := rfl
  omega

theorem node_listed_bounds (s : Store) (h : Reachable s) (id : EventId)
    (listed : NodeListed s id) :
    (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false := by
  have inv := reachable_inv s h
  obtain ⟨r, hr, _, he, _⟩ := node_id_is_event_id s inv id listed
  have lo : 1 < id.toNat := by have := (inv.nodeIds r hr).1; rwa [he] at this
  have hi : id.toNat ≤ s.lastId.toNat := by have := (inv.nodeIds r hr).2; rwa [he] at this
  exact listed_event_bounds s h id lo hi

theorem edge_listed_bounds (s : Store) (h : Reachable s) (id : EventId)
    (listed : EdgeListed s id) :
    (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false := by
  have inv := reachable_inv s h
  obtain ⟨r, hr, _, he, _⟩ := edge_id_is_event_id s inv id listed
  have lo : 1 < id.toNat := by have := (inv.edgeIds r hr).1; rwa [he] at this
  have hi : id.toNat ≤ s.lastId.toNat := by have := (inv.edgeIds r hr).2; rwa [he] at this
  exact listed_event_bounds s h id lo hi

theorem claim_listed_bounds (s : Store) (h : Reachable s) (id : EventId)
    (listed : ClaimListed s id) :
    (s.events.any fun e => e.id == id) = true ∧ (id == 1) = false := by
  have inv := reachable_inv s h
  obtain ⟨r, hr, _, he, _⟩ := claim_id_is_event_id s inv id listed
  have lo : 1 < id.toNat := by have := (inv.claimIds r hr).1; rwa [he] at this
  have hi : id.toNat ≤ s.lastId.toNat := by have := (inv.claimIds r hr).2; rwa [he] at this
  exact listed_event_bounds s h id lo hi

theorem nodeGone_listed (s : Store) (id : EventId) (gone : NodeGone s id) : NodeListed s id := by
  obtain ⟨r, hr, hn, _⟩ := gone
  exact ⟨r, hr, hn⟩

theorem edgeGone_listed (s : Store) (id : EventId) (gone : EdgeGone s id) : EdgeListed s id := by
  obtain ⟨r, hr, hn, _⟩ := gone
  exact ⟨r, hr, hn⟩

theorem claimGone_listed (s : Store) (id : EventId) (gone : ClaimGone s id) : ClaimListed s id := by
  obtain ⟨r, hr, hn, _⟩ := gone
  exact ⟨r, hr, hn⟩

theorem entityType_node_live_iff (s : Store) (h : Reachable s) (id : EventId) :
    entityType s id = .node ↔ NodeLive s id := by
  constructor
  · intro ht
    obtain ⟨hk, hr⟩ := entityType_node_live s id ht
    refine ⟨(nodeKnown_iff s id).mp hk, ?_⟩
    intro gone
    have := (nodeRetired_iff s id).mpr gone
    simp [hr] at this
  · intro live
    obtain ⟨listed, notGone⟩ := live
    have hk := (nodeKnown_iff s id).mpr listed
    have hr : s.nodeRetired id = false := by
      cases hret : s.nodeRetired id
      · rfl
      · exact absurd ((nodeRetired_iff s id).mp hret) notGone
    obtain ⟨hp, hne⟩ := node_listed_bounds s h id listed
    exact (entityType_node_iff s id).mpr
      ⟨hp, hne, kinds_find_none_of_node s h id listed, hk, hr⟩

theorem entityType_retired_node_live_iff (s : Store) (h : Reachable s) (id : EventId) :
    entityType s id = .retiredNode ↔ NodeGone s id := by
  constructor
  · intro ht
    exact (nodeRetired_iff s id).mp (entityType_retired_node s id ht)
  · intro gone
    have listed := nodeGone_listed s id gone
    have hr := (nodeRetired_iff s id).mpr gone
    obtain ⟨hp, hne⟩ := node_listed_bounds s h id listed
    exact (entityType_retired_node_iff s id).mpr
      ⟨hp, hne, kinds_find_none_of_node s h id listed, hr⟩

theorem entityType_edge_live_iff (s : Store) (h : Reachable s) (id : EventId) :
    entityType s id = .edge ↔ EdgeLive s id := by
  constructor
  · intro ht
    obtain ⟨hk, hr⟩ := entityType_edge_live s id ht
    refine ⟨(edgeKnown_iff s id).mp hk, ?_⟩
    intro gone
    have := (edgeRetired_iff s id).mpr gone
    simp [hr] at this
  · intro live
    obtain ⟨listed, notGone⟩ := live
    have hk := (edgeKnown_iff s id).mpr listed
    have hr : s.edgeRetired id = false := by
      cases hret : s.edgeRetired id
      · rfl
      · exact absurd ((edgeRetired_iff s id).mp hret) notGone
    obtain ⟨hp, hne⟩ := edge_listed_bounds s h id listed
    exact (entityType_edge_iff s id).mpr
      ⟨hp, hne, kinds_find_none_of_edge s h id listed, nodes_any_false_of_edge s h id listed, hk, hr⟩

theorem entityType_retired_edge_live_iff (s : Store) (h : Reachable s) (id : EventId) :
    entityType s id = .retiredEdge ↔ EdgeGone s id := by
  constructor
  · intro ht
    have := (entityType_retired_edge_iff s id).mp ht
    exact (edgeRetired_iff s id).mp this.2.2.2.2
  · intro gone
    have listed := edgeGone_listed s id gone
    have hr := (edgeRetired_iff s id).mpr gone
    obtain ⟨hp, hne⟩ := edge_listed_bounds s h id listed
    exact (entityType_retired_edge_iff s id).mpr
      ⟨hp, hne, kinds_find_none_of_edge s h id listed, nodes_any_false_of_edge s h id listed, hr⟩

theorem entityType_claim_live_iff (s : Store) (h : Reachable s) (id : EventId) :
    entityType s id = .claim ↔ ClaimListed s id ∧ ¬ ClaimGone s id := by
  constructor
  · intro ht
    obtain ⟨hk, hr⟩ := entityType_claim_live s id ht
    refine ⟨(claimKnown_iff s id).mp hk, ?_⟩
    intro gone
    have := (claimRetired_iff s id).mpr gone
    simp [hr] at this
  · intro live
    obtain ⟨listed, notGone⟩ := live
    have hk := (claimKnown_iff s id).mpr listed
    have hr : s.claimRetired id = false := by
      cases hret : s.claimRetired id
      · rfl
      · exact absurd ((claimRetired_iff s id).mp hret) notGone
    obtain ⟨hp, hne⟩ := claim_listed_bounds s h id listed
    exact (entityType_claim_iff s id).mpr
      ⟨hp, hne, kinds_find_none_of_claim s h id listed, nodes_any_false_of_claim s h id listed,
        edges_any_false_of_claim s h id listed, hk, hr⟩

theorem entityType_retired_claim_live_iff (s : Store) (h : Reachable s) (id : EventId) :
    entityType s id = .retiredClaim ↔ ClaimGone s id := by
  constructor
  · intro ht
    have := (entityType_retired_claim_iff s id).mp ht
    exact (claimRetired_iff s id).mp this.2.2.2.2.2
  · intro gone
    have listed := claimGone_listed s id gone
    have hr := (claimRetired_iff s id).mpr gone
    obtain ⟨hp, hne⟩ := claim_listed_bounds s h id listed
    exact (entityType_retired_claim_iff s id).mpr
      ⟨hp, hne, kinds_find_none_of_claim s h id listed, nodes_any_false_of_claim s h id listed,
        edges_any_false_of_claim s h id listed, hr⟩

theorem asOf_nodes_mem (s : Store) (atId : EventId) (r : NodeRow)
    (hr : r ∈ (asOf s atId).nodes) : r ∈ s.nodes :=
  (List.mem_filter.mp hr).1

theorem nodeByKey_create_row (s : Store) (h : Reachable s) (key : String) (v : NodeView)
    (hb : nodeByKey s key = some v) :
    ∃ r ∈ s.nodes, r.action = .create (some key) ∧ r.node = v.node := by
  have inv := reachable_inv s h
  have hv := (nodeByKey_iff s h key v).mp hb
  have hknown : s.nodeKnown v.node = true := by
    have := ((activeNodes_iff s inv v).mp hv.1).1
    simp [State.nodeLive, Bool.and_eq_true] at this
    exact this.1
  obtain ⟨r, hr, hn, _, hne⟩ :=
    node_id_is_event_id s inv v.node ((nodeKnown_iff s v.node).mp hknown)
  have ha : r.action = .create (some key) := by
    cases hact : r.action with
    | create k =>
      have hbk := nodeBirthKey_eq_create s h r hr k hact
      have hvk := ((activeNodes_iff s inv v).mp hv.1).2.1
      have : k = some key := by
        rw [hn] at hbk
        exact hbk.symm.trans (hvk.symm.trans hv.2)
      simp [this]
    | retire => exact absurd hact hne
  exact ⟨r, hr, ha, hn⟩

theorem asOf_key_history_unique (s : Store) (h : Reachable s) (a b : EventId)
    (ha : 1 ≤ a.toNat) (hb : 1 ≤ b.toNat) (key : String) (v w : NodeView)
    (hv : nodeByKey (asOf s a) key = some v)
    (hw : nodeByKey (asOf s b) key = some w) : v.node = w.node := by
  obtain ⟨r, hr, hra, hrn⟩ :=
    nodeByKey_create_row (asOf s a) (asOf_reachable s h a ha) key v hv
  obtain ⟨q, hq, hqa, hqn⟩ :=
    nodeByKey_create_row (asOf s b) (asOf_reachable s h b hb) key w hw
  have := nodeByKey_unique s (reachable_inv s h) key v.node w.node
    ⟨r, asOf_nodes_mem s a r hr, hra, hrn⟩ ⟨q, asOf_nodes_mem s b q hq, hqa, hqn⟩
  exact this

theorem nodes_persist_step (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (r : NodeRow) (hr : r ∈ s.nodes) : r ∈ s'.nodes := by
  obtain ⟨_, _, ns, _, _, _, _, hnodes, _⟩ := step_appends s s' ts op hs
  rw [hnodes]
  exact List.mem_append_right _ hr

theorem keyGone_step (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (key : String) (gone : KeyGone s.nodes key) :
    KeyGone s'.nodes key := by
  obtain ⟨r, hr, ha, q, hq, qn, qa⟩ := gone
  exact ⟨r, nodes_persist_step s s' ts op hs r hr, ha, q,
    nodes_persist_step s s' ts op hs q hq, qn, qa⟩

theorem nodeByKey_none_of_gone (s : Store) (h : Reachable s) (key : String)
    (gone : KeyGone s.nodes key) : nodeByKey s key = none := by
  cases hb : nodeByKey s key with
  | none => rfl
  | some v =>
    obtain ⟨r, hr, ha, hn⟩ := nodeByKey_create_row s h key v hb
    obtain ⟨q, hq, qa, p, hp, pn, pret⟩ := gone
    have same : q.node = r.node :=
      nodeByKey_unique s (reachable_inv s h) key q.node r.node ⟨q, hq, qa, rfl⟩ ⟨r, hr, ha, rfl⟩
    have live := ((nodeByKey_iff s h key v).mp hb).1
    have hlive := ((activeNodes_iff s (reachable_inv s h) v).mp live).1
    have goneN : NodeGone s v.node := ⟨p, hp, pn.trans (same.trans hn), pret⟩
    have : s.nodeRetired v.node = true := (nodeRetired_iff s v.node).mpr goneN
    simp [State.nodeLive, this] at hlive

theorem retired_key_non_resurrection (s s' : Store) (h : Reachable s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') (key : String)
    (gone : KeyGone s.nodes key) :
    nodeByKey s' key = none ∧ KeyGone s'.nodes key := by
  have gone' := keyGone_step s s' ts op hs key gone
  have hs' : Reachable s' := Reachable.step s s' ts op h hs
  exact ⟨nodeByKey_none_of_gone s' hs' key gone', gone'⟩

theorem blockedBy_of_dependsOn (s : Store) (n : NodeId) (dependsOn doneKinds : List KindName)
    (hb : blockedBy s n dependsOn doneKinds = true) :
    blockedBy s n [] doneKinds = true := by
  obtain ⟨e, he, hs, _, hl, hdone⟩ := (blockedBy_iff s n dependsOn doneKinds).mp hb
  exact (blockedBy_iff s n [] doneKinds).mpr ⟨e, he, hs, Or.inl rfl, hl, hdone⟩

theorem readyFiltered_empty_dependsOn_sub (s : Store) (ts : Timestamp)
    (dependsOn doneKinds allOf anyOf noneOf : List KindName) :
    ∀ v ∈ readyFiltered s ts [] doneKinds allOf anyOf noneOf,
      v ∈ readyFiltered s ts dependsOn doneKinds allOf anyOf noneOf := by
  intro v hv
  obtain ⟨hr, ha, hy, hn, hnd, hnb⟩ :=
    (readyFiltered_iff s ts [] doneKinds allOf anyOf noneOf v).mp hv
  refine (readyFiltered_iff s ts dependsOn doneKinds allOf anyOf noneOf v).mpr
    ⟨hr, ha, hy, hn, hnd, ?_⟩
  intro hex
  have hb' : blockedBy s v.node dependsOn doneKinds = true :=
    (blockedBy_iff s v.node dependsOn doneKinds).mpr hex
  have hb0 : blockedBy s v.node [] doneKinds = true :=
    blockedBy_of_dependsOn s v.node dependsOn doneKinds hb'
  exact hnb ((blockedBy_iff s v.node [] doneKinds).mp hb0)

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
    exact hn.1.1.1
  have ho' : older.status = .leased := by
    simp only [Bool.and_eq_true, beq_iff_eq] at ho
    exact ho.1.1.1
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


class KindLabel (L : Type) where
  isEmpty : L → Bool
  byteLen : L → Nat

instance : KindLabel KindName where
  isEmpty := String.isEmpty
  byteLen := String.utf8ByteSize

structure LabelMap (L M : Type) [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M] where
  toFun : L → M
  injective : ∀ a b, toFun a = toFun b → a = b
  preservesEmpty : ∀ a, KindLabel.isEmpty (toFun a) = KindLabel.isEmpty a
  preservesByteLen : ∀ a, KindLabel.byteLen (toFun a) = KindLabel.byteLen a

def Op.mapLabels {L M : Type} (f : L → M) : Op L → Op M
  | .addKind k => .addKind (f k)
  | .retireKind k => .retireKind (f k)
  | .createNode key k v => .createNode key (f k) v
  | .setNodeKind n k v => .setNodeKind n (f k) v
  | .unsetNodeKind n k => .unsetNodeKind n (f k)
  | .retireNode n => .retireNode n
  | .createEdge a b k => .createEdge a b (f k)
  | .labelEdge e k => .labelEdge e (f k)
  | .retireEdge e => .retireEdge e
  | .acquireClaim n h x => .acquireClaim n h x
  | .retireClaim c => .retireClaim c
  | .transferClaim o h x => .transferClaim o h x

def KindRow.mapLabels {L M : Type} (f : L → M) (r : KindRow L) : KindRow M :=
  { r with kind := f r.kind }

def NodeKindRow.mapLabels {L M : Type} (f : L → M) (r : NodeKindRow L) : NodeKindRow M :=
  { r with kind := f r.kind }

def EdgeEntry.mapLabels {L M : Type} (f : L → M) : EdgeEntry L → EdgeEntry M
  | .linked k => .linked (f k)
  | .retired => .retired

def EdgeRow.mapLabels {L M : Type} (f : L → M) (r : EdgeRow L) : EdgeRow M :=
  { r with entry := r.entry.mapLabels f }

def State.mapLabels {L M : Type} (f : L → M) (s : State L) : State M :=
  { events := s.events
    kinds := s.kinds.map (KindRow.mapLabels f)
    nodes := s.nodes
    nodeKinds := s.nodeKinds.map (NodeKindRow.mapLabels f)
    edges := s.edges.map (EdgeRow.mapLabels f)
    claims := s.claims }

def validKindG {L : Type} [KindLabel L] (k : L) : Bool := !KindLabel.isEmpty k

def labelTextSize {L : Type} [KindLabel L] (k : L) : Nat := 4 + KindLabel.byteLen k

def opSizeG {L : Type} [KindLabel L] : Op L → Nat
  | .addKind k => 1 + labelTextSize k
  | .retireKind k => 1 + labelTextSize k
  | .createNode key k v => 1 + valueSize key + labelTextSize k + valueSize v
  | .setNodeKind _ k v => 1 + 8 + labelTextSize k + valueSize v
  | .unsetNodeKind _ k => 1 + 8 + labelTextSize k
  | .retireNode _ => 1 + 8
  | .createEdge _ _ k => 1 + 8 + 8 + labelTextSize k
  | .labelEdge _ k => 1 + 8 + labelTextSize k
  | .retireEdge _ => 1 + 8
  | .acquireClaim _ h _ => 1 + 8 + textSize h + 8
  | .retireClaim _ => 1 + 8
  | .transferClaim _ h _ => 1 + 8 + textSize h + 8

def limitRulesG {L : Type} [KindLabel L] (s : State L) (ts : Timestamp) (op : Op L) : Rules :=
  [(.tooLarge, decide (maxPayload < opSizeG op)),
   (.idsExhausted, decide (maxEventId ≤ s.lastId.toNat)),
   (.clockRewind, decide (ts < s.lastTime))]

def kindRulesG {L : Type} [DecidableEq L] [KindLabel L] (kinds : List (KindRow L)) : Op L → Rules
  | .addKind k =>
    [(.emptyKind, !validKindG k), (.kindWasRetired, kindRetired kinds k), (.kindExists, kindKnown kinds k)]
  | .retireKind k =>
    [(.emptyKind, !validKindG k), (.kindUnknown, !kindKnown kinds k), (.kindAlreadyRetired, kindRetired kinds k)]
  | .createNode _ k _ => [(.kindInactive, !kindActive kinds k)]
  | .setNodeKind _ k _ => [(.kindInactive, !kindActive kinds k)]
  | .createEdge _ _ k => [(.kindInactive, !kindActive kinds k)]
  | .labelEdge _ k => [(.kindInactive, !kindActive kinds k)]
  | _ => []

def keyRulesG {L : Type} (nodes : List NodeRow) : Op L → Rules
  | .createNode key _ _ =>
    [(.emptyKey, emptyKey key),
     (.keyWasRetired, match key with | some k => keyRetired nodes k | none => false),
     (.keyExists, match key with | some k => keyKnown nodes k | none => false)]
  | _ => []

def graphRulesG {L : Type} [DecidableEq L] (s : State L) (ts : Timestamp) : Op L → Rules
  | .addKind _ => []
  | .retireKind _ => []
  | .createNode _ _ _ => []
  | .setNodeKind n _ _ => [(.nodeUnknown, !s.nodeKnown n), (.nodeRetired, s.nodeRetired n)]
  | .unsetNodeKind n k =>
    [(.nodeUnknown, !s.nodeKnown n), (.nodeRetired, s.nodeRetired n),
     (.nodeKindNotPresent, !s.nodeHasKind n k)]
  | .retireNode n => [(.nodeUnknown, !s.nodeKnown n), (.nodeRetired, s.nodeRetired n)]
  | .createEdge a b k =>
    [(.endpointUnknown, !s.nodeKnown a || !s.nodeKnown b),
     (.endpointRetired, s.nodeRetired a || s.nodeRetired b),
     (.edgeExists, s.edgeTripleActive a b k)]
  | .labelEdge e k =>
    [(.edgeUnknown, !s.edgeKnown e),
     (.edgeRetired, s.edgeRetired e),
     (.endpointRetired, s.storedEndpointRetired e),
     (.edgeExists, match s.edgeEndpoints e with
       | none => false
       | some (a, b) => s.edgeTripleActive a b k)]
  | .retireEdge e => [(.edgeUnknown, !s.edgeKnown e), (.edgeRetired, s.edgeRetired e)]
  | .acquireClaim n _ x =>
    [(.claimNodeUnknown, !s.nodeKnown n),
     (.claimNodeRetired, s.nodeRetired n),
     (.expiryNotFuture, decide (x ≤ ts)),
     (.nodeHeld, s.nodeHeld n ts)]
  | .retireClaim c =>
    match s.leaseOf c with
    | none => [(.claimUnknown, true)]
    | some _ => [(.claimAlreadyRetired, s.claimRetired c)]
  | .transferClaim o _ x =>
    match s.leaseOf o with
    | none => [(.claimUnknown, true)]
    | some old =>
      [(.claimAlreadyRetired, s.claimRetired o),
       (.transferNodeRetired, s.nodeRetired old.node),
       (.claimExpired, decide (old.expiresAt ≤ ts)),
       (.expiryNotFuture, decide (x ≤ ts))]

def rulesG {L : Type} [DecidableEq L] [KindLabel L] (s : State L) (ts : Timestamp) (op : Op L) : Rules :=
  limitRulesG s ts op ++ keyRulesG s.nodes op ++ kindRulesG s.kinds op ++ graphRulesG s ts op

def checkG {L : Type} [DecidableEq L] [KindLabel L] (s : State L) (ts : Timestamp) (op : Op L) : Option Reject :=
  firstBroken (rulesG s ts op)

def applyNodesG {L : Type} (id : EventId) (s : State L) : Op L → List NodeRow
  | .createNode key _ _ => ⟨id, id, .create key⟩ :: s.nodes
  | .retireNode n => ⟨id, n, .retire⟩ :: s.nodes
  | _ => s.nodes

def applyNodeKindsG {L : Type} (id : EventId) (s : State L) : Op L → List (NodeKindRow L)
  | .createNode _ k v => ⟨id, id, k, .set v⟩ :: s.nodeKinds
  | .setNodeKind n k v => ⟨id, n, k, .set v⟩ :: s.nodeKinds
  | .unsetNodeKind n k => ⟨id, n, k, .unset⟩ :: s.nodeKinds
  | _ => s.nodeKinds

def applyEdgesG {L : Type} (id : EventId) (s : State L) : Op L → List (EdgeRow L)
  | .createEdge a b k => ⟨id, id, a, b, .linked k⟩ :: s.edges
  | .labelEdge e k =>
    match s.edgeEndpoints e with
    | none => s.edges
    | some (a, b) => ⟨id, e, a, b, .linked k⟩ :: s.edges
  | .retireEdge e =>
    match s.edgeEndpoints e with
    | none => s.edges
    | some (a, b) => ⟨id, e, a, b, .retired⟩ :: s.edges
  | _ => s.edges

def applyClaimsG {L : Type} (id : EventId) (s : State L) : Op L → List ClaimRow
  | .acquireClaim n h x => ⟨id, id, n, h, .leased, x⟩ :: s.claims
  | .retireClaim c =>
    match s.leaseOf c with
    | none => s.claims
    | some old => retiredRow id old :: s.claims
  | .transferClaim o h x =>
    match s.leaseOf o with
    | none => s.claims
    | some old => ⟨id, id, old.node, h, .leased, x⟩ :: retiredRow id old :: s.claims
  | _ => s.claims

def applyG {L : Type} (s : State L) (ts : Timestamp) (op : Op L) : State L :=
  let id := s.lastId + 1
  { events := ⟨id, ts⟩ :: s.events
    kinds := applyKinds id s.kinds op
    nodes := applyNodesG id s op
    nodeKinds := applyNodeKindsG id s op
    edges := applyEdgesG id s op
    claims := applyClaimsG id s op }

def stepG {L : Type} [DecidableEq L] [KindLabel L] (s : State L) (ts : Timestamp) (op : Op L) :
    Except Reject (State L) :=
  match checkG s ts op with
  | some r => .error r
  | none => .ok (applyG s ts op)

def replayOpsG {L : Type} [DecidableEq L] [KindLabel L] (s : State L) :
    List (Timestamp × Op L) → Except Reject (State L)
  | [] => .ok s
  | (ts, op) :: rest =>
    match stepG s ts op with
    | .error r => .error r
    | .ok s' => replayOpsG s' rest

inductive ReachableG {L : Type} [DecidableEq L] [KindLabel L] : State L → Prop where
  | genesis (t0 : Timestamp) : ReachableG (genesis t0)
  | step (s s' : State L) (ts : Timestamp) (op : Op L)
      (before : ReachableG s) (accepted : stepG s ts op = .ok s') : ReachableG s'

structure InvG {L : Type} [KindLabel L] (s : State L) : Prop where
  started : s.events ≠ []
  dense : EventsDense s.events
  ordered : TimesOrdered s.events
  bounded : s.lastId.toNat ≤ maxEventId
  kindIds : ∀ r ∈ s.kinds, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  nodeIds : ∀ r ∈ s.nodes, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  nodeKindIds : ∀ r ∈ s.nodeKinds, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  edgeIds : ∀ r ∈ s.edges, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  claimIds : ∀ r ∈ s.claims, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  noEmptyKind : ∀ r ∈ s.kinds, validKindG r.kind = true
  noEmptyKey : ∀ r ∈ s.nodes, ∀ key, r.action = .create (some key) → key ≠ ""
  uniqueKey : s.nodes.Pairwise fun newer older =>
    ∀ k, newer.action = .create (some k) → older.action ≠ .create (some k)
  kindLife : s.kinds.Pairwise fun newer older =>
    newer.kind = older.kind → newer.action = .retire ∧ older.action = .add
  kindBorn : ∀ r ∈ s.kinds, KindIs s.kinds r.kind .add
  nodeKindsListed : ∀ r ∈ s.nodeKinds, KindListed s.kinds r.kind
  edgeKinds : ∀ r ∈ s.edges, ∀ k, r.entry = .linked k → KindListed s.kinds k
  nodeLife : s.nodes.Pairwise fun newer older =>
    newer.node = older.node → older.action ≠ .retire
  nodeBorn : ∀ r ∈ s.nodes, ∃ b ∈ s.nodes,
    b.node = r.node ∧ b.action ≠ .retire ∧ b.eventId = b.node
  nodeKindNodes : ∀ r ∈ s.nodeKinds, NodeListed s r.node
  nodeRowsSorted : RowsSortedBy NodeRow.eventId s.nodes
  nodeKindRowsSorted : RowsSortedBy (fun r : NodeKindRow L => r.eventId) s.nodeKinds
  edgeLife : s.edges.Pairwise fun newer older =>
    newer.edge = older.edge →
      older.entry ≠ .retired ∧ newer.src = older.src ∧ newer.dst = older.dst
  edgeBorn : ∀ r ∈ s.edges, ∃ b ∈ s.edges,
    b.edge = r.edge ∧ b.entry ≠ .retired ∧ b.eventId = b.edge
  edgeEnds : ∀ r ∈ s.edges, NodeListed s r.src ∧ NodeListed s r.dst
  uniqueActiveEdge : ∀ r1 ∈ s.edges, ∀ r2 ∈ s.edges,
    r1.eventId = r1.edge → r2.eventId = r2.edge →
      s.edgeRetired r1.edge = false → s.edgeRetired r2.edge = false →
        r1.src = r2.src → r1.dst = r2.dst →
          s.currentEdgeKind r1.edge = s.currentEdgeKind r2.edge →
            s.currentEdgeKind r1.edge ≠ none → r1.edge = r2.edge
  claimLife : s.claims.Pairwise fun newer older =>
    newer.claim = older.claim →
      older.status = .leased ∧ newer = retiredRow newer.eventId older
  claimBorn : ∀ r ∈ s.claims, ∃ b ∈ s.claims, b.claim = r.claim ∧ b.status = .leased
  claimNamed : ∀ r ∈ s.claims, r.status = .leased → r.claim = r.eventId
  claimNodes : ∀ r ∈ s.claims, NodeListed s r.node
  oneLease : s.claims.Pairwise fun newer older =>
    newer.status = .leased → older.status = .leased → newer.node = older.node →
      ClaimGone s older.claim ∨ older.expiresAt ≤ s.lastTime

def asOfG {L : Type} (s : State L) (atId : EventId) : State L :=
  { events := s.events.filter fun e => decide (e.id.toNat ≤ atId.toNat)
    kinds := s.kinds.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    nodes := s.nodes.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    nodeKinds := s.nodeKinds.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    edges := s.edges.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    claims := s.claims.filter fun r => decide (r.eventId.toNat ≤ atId.toNat) }

theorem opSizeG_eq (op : Op KindName) : opSizeG op = opSize op := by
  cases op <;> rfl

theorem limitRulesG_eq (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    limitRulesG s ts op = limitRules s ts op := by
  simp [limitRulesG, limitRules, opSizeG_eq]

theorem kindRulesG_eq (ks : List (KindRow KindName)) (op : Op KindName) :
    kindRulesG ks op = kindRules ks op := by
  cases op <;> rfl

theorem keyRulesG_eq (ns : List NodeRow) (op : Op KindName) :
    keyRulesG ns op = keyRules ns op := by
  cases op <;> rfl

theorem graphRulesG_eq (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    graphRulesG s ts op = graphRules s ts op := by
  cases op <;> rfl

theorem rulesG_eq (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    rulesG s ts op = rules s ts op := by
  simp [rulesG, rules, limitRulesG_eq, keyRulesG_eq, kindRulesG_eq, graphRulesG_eq]

theorem checkG_eq (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    checkG s ts op = check s ts op := by
  simp [checkG, check, rulesG_eq]

theorem applyG_eq (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    applyG s ts op = apply s ts op := by
  cases op <;> rfl

theorem stepG_eq (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    stepG s ts op = step s ts op := by
  unfold stepG step
  rw [checkG_eq, applyG_eq]
  cases check s ts op <;> rfl

theorem reachableG_iff (s : State KindName) : ReachableG s ↔ Reachable s := by
  constructor
  · intro h
    induction h with
    | genesis t0 => exact .genesis t0
    | step s s' ts op _ acc ih =>
      rw [stepG_eq] at acc
      exact .step s s' ts op ih acc
  · intro h
    induction h with
    | genesis t0 => exact .genesis t0
    | step s s' ts op _ acc ih =>
      rw [← stepG_eq] at acc
      exact .step s s' ts op ih acc

theorem invG_iff (s : State KindName) : InvG s ↔ Inv s := by
  constructor
  · intro h
    exact
      { started := h.started
        dense := h.dense
        ordered := h.ordered
        bounded := h.bounded
        kindIds := h.kindIds
        nodeIds := h.nodeIds
        nodeKindIds := h.nodeKindIds
        edgeIds := h.edgeIds
        claimIds := h.claimIds
        noEmptyKind := h.noEmptyKind
        noEmptyKey := h.noEmptyKey
        uniqueKey := h.uniqueKey
        kindLife := h.kindLife
        kindBorn := h.kindBorn
        nodeKindsListed := h.nodeKindsListed
        edgeKinds := h.edgeKinds
        nodeLife := h.nodeLife
        nodeBorn := h.nodeBorn
        nodeKindNodes := h.nodeKindNodes
        nodeRowsSorted := h.nodeRowsSorted
        nodeKindRowsSorted := h.nodeKindRowsSorted
        edgeLife := h.edgeLife
        edgeBorn := h.edgeBorn
        edgeEnds := h.edgeEnds
        uniqueActiveEdge := h.uniqueActiveEdge
        claimLife := h.claimLife
        claimBorn := h.claimBorn
        claimNamed := h.claimNamed
        claimNodes := h.claimNodes
        oneLease := h.oneLease }
  · intro h
    exact
      { started := h.started
        dense := h.dense
        ordered := h.ordered
        bounded := h.bounded
        kindIds := h.kindIds
        nodeIds := h.nodeIds
        nodeKindIds := h.nodeKindIds
        edgeIds := h.edgeIds
        claimIds := h.claimIds
        noEmptyKind := h.noEmptyKind
        noEmptyKey := h.noEmptyKey
        uniqueKey := h.uniqueKey
        kindLife := h.kindLife
        kindBorn := h.kindBorn
        nodeKindsListed := h.nodeKindsListed
        edgeKinds := h.edgeKinds
        nodeLife := h.nodeLife
        nodeBorn := h.nodeBorn
        nodeKindNodes := h.nodeKindNodes
        nodeRowsSorted := h.nodeRowsSorted
        nodeKindRowsSorted := h.nodeKindRowsSorted
        edgeLife := h.edgeLife
        edgeBorn := h.edgeBorn
        edgeEnds := h.edgeEnds
        uniqueActiveEdge := h.uniqueActiveEdge
        claimLife := h.claimLife
        claimBorn := h.claimBorn
        claimNamed := h.claimNamed
        claimNodes := h.claimNodes
        oneLease := h.oneLease }

theorem asOfG_eq (s : State KindName) (atId : EventId) : asOfG s atId = asOf s atId := rfl

theorem beq_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (a b : L) :
    (f.toFun a == f.toFun b) = (a == b) := by
  by_cases h : a = b
  · subst h; simp
  · have hne : f.toFun a ≠ f.toFun b := fun eq => h (f.injective a b eq)
    rw [beq_false_of_ne hne, beq_false_of_ne h]

theorem validKindG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (k : L) :
    validKindG (f.toFun k) = validKindG k := by
  simp [validKindG, f.preservesEmpty]

theorem labelTextSize_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (k : L) :
    labelTextSize (f.toFun k) = labelTextSize k := by
  simp [labelTextSize, f.preservesByteLen]

theorem opSizeG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (op : Op L) :
    opSizeG (op.mapLabels f.toFun) = opSizeG op := by
  cases op <;> simp [Op.mapLabels, opSizeG, labelTextSize_mapLabels]

theorem kindKnown_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (ks : List (KindRow L)) (k : L) :
    kindKnown (ks.map (KindRow.mapLabels f.toFun)) (f.toFun k) = kindKnown ks k := by
  induction ks with
  | nil => rfl
  | cons r rs ih =>
    simp [kindKnown, KindRow.mapLabels, beq_mapLabels] at ih ⊢
    exact congrArg (fun b => (r.kind == k) || b) ih

theorem kindRetired_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (ks : List (KindRow L)) (k : L) :
    kindRetired (ks.map (KindRow.mapLabels f.toFun)) (f.toFun k) = kindRetired ks k := by
  induction ks with
  | nil => rfl
  | cons r rs ih =>
    simp [kindRetired, KindRow.mapLabels, beq_mapLabels] at ih ⊢
    exact congrArg (fun b => ((r.kind == k) && (r.action == .retire)) || b) ih

theorem kindActive_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (ks : List (KindRow L)) (k : L) :
    kindActive (ks.map (KindRow.mapLabels f.toFun)) (f.toFun k) = kindActive ks k := by
  simp [kindActive, kindKnown_mapLabels, kindRetired_mapLabels]

theorem find_map_comm {α β : Type} (g : α → β) (p : β → Bool) (q : α → Bool)
    (hpq : ∀ x, p (g x) = q x) (xs : List α) :
    (xs.map g).find? p = (xs.find? q).map g := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.map_cons, List.find?_cons, hpq]
    cases q x
    · exact ih
    · rfl

theorem latestNodeKind_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (n : NodeId) (k : L) :
    (s.mapLabels f.toFun).latestNodeKind n (f.toFun k) =
      (s.latestNodeKind n k).map (NodeKindRow.mapLabels f.toFun) := by
  unfold State.latestNodeKind State.mapLabels
  exact find_map_comm (NodeKindRow.mapLabels f.toFun)
    (fun r => r.node == n && r.kind == f.toFun k)
    (fun r => r.node == n && r.kind == k)
    (fun r => by simp [NodeKindRow.mapLabels, beq_mapLabels])
    s.nodeKinds

theorem nodeHasKind_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (n : NodeId) (k : L) :
    (s.mapLabels f.toFun).nodeHasKind n (f.toFun k) = s.nodeHasKind n k := by
  unfold State.nodeHasKind
  rw [latestNodeKind_mapLabels]
  have hlive : (s.mapLabels f.toFun).nodeLive n = s.nodeLive n := rfl
  rw [hlive]
  cases s.latestNodeKind n k <;> rfl

theorem edgeEntry_isRetired_mapLabels {L M : Type} (f : L → M) (e : EdgeEntry L) :
    (e.mapLabels f).isRetired = e.isRetired := by
  cases e <;> rfl

theorem edgeKnown_mapLabels {L M : Type} (f : L → M) (s : State L) (e : EdgeId) :
    (s.mapLabels f).edgeKnown e = s.edgeKnown e := by
  unfold State.edgeKnown State.mapLabels
  induction s.edges with
  | nil => rfl
  | cons r rs ih =>
    simp only [List.map_cons, List.any_cons, EdgeRow.mapLabels]
    exact congrArg (fun b => (r.edge == e) || b) ih

theorem edgeRetired_mapLabels {L M : Type} (f : L → M) (s : State L) (e : EdgeId) :
    (s.mapLabels f).edgeRetired e = s.edgeRetired e := by
  unfold State.edgeRetired State.mapLabels
  induction s.edges with
  | nil => rfl
  | cons r rs ih =>
    simp only [List.map_cons, List.any_cons, EdgeRow.mapLabels, edgeEntry_isRetired_mapLabels]
    exact congrArg (fun b => ((r.edge == e) && r.entry.isRetired) || b) ih

theorem edgeEndpoints_mapLabels {L M : Type} (f : L → M) (s : State L) (e : EdgeId) :
    (s.mapLabels f).edgeEndpoints e = s.edgeEndpoints e := by
  unfold State.edgeEndpoints State.mapLabels
  rw [find_map_comm (EdgeRow.mapLabels f) (fun r => r.edge == e) (fun r => r.edge == e)
    (fun r => rfl) s.edges]
  cases s.edges.find? (fun r => r.edge == e) <;> rfl

theorem storedEndpointRetired_mapLabels {L M : Type} (f : L → M) (s : State L) (e : EdgeId) :
    (s.mapLabels f).storedEndpointRetired e = s.storedEndpointRetired e := by
  unfold State.storedEndpointRetired
  rw [edgeEndpoints_mapLabels]
  rfl

theorem currentEdgeKind_mapLabels {L M : Type} (f : L → M) (s : State L) (e : EdgeId) :
    (s.mapLabels f).currentEdgeKind e = (s.currentEdgeKind e).map f := by
  unfold State.currentEdgeKind
  have hf : (s.mapLabels f).edges.find? (fun r => r.edge == e) =
      (s.edges.find? (fun r => r.edge == e)).map (EdgeRow.mapLabels f) :=
    find_map_comm (EdgeRow.mapLabels f) (fun r => r.edge == e) (fun r => r.edge == e)
      (fun _ => rfl) s.edges
  rw [hf, edgeRetired_mapLabels]
  cases s.edges.find? (fun r => r.edge == e) with
  | none => rfl
  | some r =>
    simp only [Option.map_some, EdgeRow.mapLabels]
    cases r.entry with
    | retired => rfl
    | linked k =>
      cases s.edgeRetired e <;> rfl

theorem option_beq_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (o : Option L) (k : L) :
    (o.map f.toFun == some (f.toFun k)) = (o == some k) := by
  cases o with
  | none => rfl
  | some x =>
    simp [beq_mapLabels]

theorem edgeTripleActive_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (a b : NodeId) (k : L) :
    (s.mapLabels f.toFun).edgeTripleActive a b (f.toFun k) = s.edgeTripleActive a b k := by
  unfold State.edgeTripleActive
  have hcur : ∀ e, ((s.mapLabels f.toFun).currentEdgeKind e == some (f.toFun k)) =
      (s.currentEdgeKind e == some k) := fun e => by
    rw [currentEdgeKind_mapLabels, option_beq_mapLabels]
  change (s.edges.map (EdgeRow.mapLabels f.toFun)).any _ = s.edges.any _
  rw [List.any_map]
  congr 1
  funext r
  simp [Function.comp_def, EdgeRow.mapLabels, hcur]

theorem limitRulesG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (ts : Timestamp) (op : Op L) :
    limitRulesG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) = limitRulesG s ts op := by
  unfold limitRulesG
  rw [opSizeG_mapLabels]
  rfl

theorem kindRulesG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (ks : List (KindRow L)) (op : Op L) :
    kindRulesG (ks.map (KindRow.mapLabels f.toFun)) (op.mapLabels f.toFun) = kindRulesG ks op := by
  cases op <;> simp [kindRulesG, Op.mapLabels, validKindG_mapLabels,
    kindKnown_mapLabels, kindRetired_mapLabels, kindActive_mapLabels]

theorem keyRulesG_mapLabels {L M : Type} (f : L → M) (ns : List NodeRow) (op : Op L) :
    keyRulesG ns (op.mapLabels f) = keyRulesG ns op := by
  cases op <;> rfl

theorem graphRulesG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (ts : Timestamp) (op : Op L) :
    graphRulesG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) = graphRulesG s ts op := by
  cases op with
  | unsetNodeKind n k =>
    simp only [graphRulesG, Op.mapLabels]
    rw [nodeHasKind_mapLabels]
    rfl
  | createEdge a b k =>
    simp only [graphRulesG, Op.mapLabels]
    rw [edgeTripleActive_mapLabels]
    rfl
  | labelEdge e k =>
    simp only [graphRulesG, Op.mapLabels]
    rw [edgeKnown_mapLabels, edgeRetired_mapLabels, storedEndpointRetired_mapLabels,
      edgeEndpoints_mapLabels]
    cases s.edgeEndpoints e with
    | none => rfl
    | some p =>
      simp only [edgeTripleActive_mapLabels]
  | retireEdge e =>
    simp only [graphRulesG, Op.mapLabels]
    rw [edgeKnown_mapLabels, edgeRetired_mapLabels]
  | addKind _ | retireKind _ | createNode _ _ _ | setNodeKind _ _ _ | retireNode _
  | acquireClaim _ _ _ | retireClaim _ | transferClaim _ _ _ =>
    rfl

theorem rulesG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (ts : Timestamp) (op : Op L) :
    rulesG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) = rulesG s ts op := by
  unfold rulesG
  rw [limitRulesG_mapLabels, graphRulesG_mapLabels]
  simp only [State.mapLabels, keyRulesG_mapLabels, kindRulesG_mapLabels]

theorem checkG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (ts : Timestamp) (op : Op L) :
    checkG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) = checkG s ts op := by
  simp [checkG, rulesG_mapLabels]

theorem applyG_mapLabels {L M : Type} (f : L → M) (s : State L) (ts : Timestamp) (op : Op L) :
    applyG (s.mapLabels f) ts (op.mapLabels f) = (applyG s ts op).mapLabels f := by
  cases op with
  | labelEdge e k =>
    simp only [applyG, Op.mapLabels, applyEdgesG]
    rw [edgeEndpoints_mapLabels]
    cases s.edgeEndpoints e <;> rfl
  | retireEdge e =>
    simp only [applyG, Op.mapLabels, applyEdgesG]
    rw [edgeEndpoints_mapLabels]
    cases s.edgeEndpoints e <;> rfl
  | addKind _ | retireKind _ | createNode _ _ _ | setNodeKind _ _ _ | unsetNodeKind _ _
  | retireNode _ | createEdge _ _ _ | acquireClaim _ _ _ | retireClaim _ | transferClaim _ _ _ =>
    rfl

theorem stepG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (ts : Timestamp) (op : Op L) :
    stepG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) =
      (stepG s ts op).map (State.mapLabels f.toFun) := by
  unfold stepG
  rw [checkG_mapLabels, applyG_mapLabels]
  cases checkG s ts op <;> rfl

theorem replayOpsG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (ops : List (Timestamp × Op L)) :
    replayOpsG (s.mapLabels f.toFun) (ops.map fun p => (p.1, p.2.mapLabels f.toFun)) =
      (replayOpsG s ops).map (State.mapLabels f.toFun) := by
  induction ops generalizing s with
  | nil => rfl
  | cons p rest ih =>
    rcases p with ⟨ts, op⟩
    simp only [List.map_cons, replayOpsG, stepG_mapLabels]
    cases stepG s ts op with
    | error r => rfl
    | ok s' => exact ih s'

theorem reachableG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (h : ReachableG s) :
    ReachableG (s.mapLabels f.toFun) := by
  induction h with
  | genesis t0 => exact .genesis t0
  | step s s' ts op _ acc ih =>
    have hstep : stepG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) =
        .ok (s'.mapLabels f.toFun) := by
      rw [stepG_mapLabels, acc]
      rfl
    exact .step _ _ ts (op.mapLabels f.toFun) ih hstep

theorem invG_mapLabels {L M : Type} [DecidableEq L] [DecidableEq M] [KindLabel L] [KindLabel M]
    (f : LabelMap L M) (s : State L) (h : InvG s) :
    InvG (s.mapLabels f.toFun) := by
  refine
    { started := h.started
      dense := h.dense
      ordered := h.ordered
      bounded := h.bounded
      kindIds := ?_
      nodeIds := h.nodeIds
      nodeKindIds := ?_
      edgeIds := ?_
      claimIds := h.claimIds
      noEmptyKind := ?_
      noEmptyKey := h.noEmptyKey
      uniqueKey := h.uniqueKey
      kindLife := ?_
      kindBorn := ?_
      nodeKindsListed := ?_
      edgeKinds := ?_
      nodeLife := h.nodeLife
      nodeBorn := h.nodeBorn
      nodeKindNodes := ?_
      nodeRowsSorted := h.nodeRowsSorted
      nodeKindRowsSorted := ?_
      edgeLife := ?_
      edgeBorn := ?_
      edgeEnds := ?_
      uniqueActiveEdge := ?_
      claimLife := h.claimLife
      claimBorn := h.claimBorn
      claimNamed := h.claimNamed
      claimNodes := h.claimNodes
      oneLease := h.oneLease }
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    exact h.kindIds r0 hr0
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    exact h.nodeKindIds r0 hr0
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    exact h.edgeIds r0 hr0
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    rw [KindRow.mapLabels, validKindG_mapLabels]
    exact h.noEmptyKind r0 hr0
  · rw [State.mapLabels, List.pairwise_map]
    refine h.kindLife.imp ?_
    intro newer older hp heq
    exact hp (f.injective newer.kind older.kind heq)
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    obtain ⟨b, hb, hbk, hba⟩ := h.kindBorn r0 hr0
    exact ⟨b.mapLabels f.toFun, List.mem_map.mpr ⟨b, hb, rfl⟩, congrArg f.toFun hbk, hba⟩
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    obtain ⟨b, hb, hbk⟩ := h.nodeKindsListed r0 hr0
    exact ⟨b.mapLabels f.toFun, List.mem_map.mpr ⟨b, hb, rfl⟩, congrArg f.toFun hbk⟩
  · intro r hr k he
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    cases hre : r0.entry with
    | retired =>
      simp [EdgeRow.mapLabels, hre, EdgeEntry.mapLabels] at he
    | linked k0 =>
      simp only [EdgeRow.mapLabels, hre, EdgeEntry.mapLabels, EdgeEntry.linked.injEq] at he
      subst he
      obtain ⟨b, hb, hbk⟩ := h.edgeKinds r0 hr0 k0 hre
      exact ⟨b.mapLabels f.toFun, List.mem_map.mpr ⟨b, hb, rfl⟩, congrArg f.toFun hbk⟩
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    exact h.nodeKindNodes r0 hr0
  · unfold RowsSortedBy at *
    rw [State.mapLabels, List.pairwise_map]
    exact h.nodeKindRowsSorted
  · rw [State.mapLabels, List.pairwise_map]
    refine h.edgeLife.imp ?_
    intro newer older hp heq
    obtain ⟨hne, hsrc, hdst⟩ := hp heq
    refine ⟨?_, hsrc, hdst⟩
    cases ho : older.entry with
    | retired => exact absurd ho hne
    | linked _ => simp [EdgeRow.mapLabels, ho, EdgeEntry.mapLabels]
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    obtain ⟨b, hb, hbe, hbn, hbid⟩ := h.edgeBorn r0 hr0
    refine ⟨b.mapLabels f.toFun, List.mem_map.mpr ⟨b, hb, rfl⟩, hbe, ?_, hbid⟩
    cases hbe' : b.entry with
    | retired => exact absurd hbe' hbn
    | linked _ => simp [EdgeRow.mapLabels, hbe', EdgeEntry.mapLabels]
  · intro r hr
    rcases List.mem_map.mp hr with ⟨r0, hr0, rfl⟩
    exact h.edgeEnds r0 hr0
  · intro r1 hr1 r2 hr2 h1id h2id h1ret h2ret hsrc hdst hkind hsome
    rcases List.mem_map.mp hr1 with ⟨a1, ha1, rfl⟩
    rcases List.mem_map.mp hr2 with ⟨a2, ha2, rfl⟩
    rw [edgeRetired_mapLabels] at h1ret h2ret
    rw [currentEdgeKind_mapLabels, currentEdgeKind_mapLabels] at hkind
    rw [currentEdgeKind_mapLabels] at hsome
    simp only [EdgeRow.mapLabels] at h1id h2id h1ret h2ret hsrc hdst hkind hsome
    have hkind0 : s.currentEdgeKind a1.edge = s.currentEdgeKind a2.edge := by
      cases h1 : s.currentEdgeKind a1.edge <;> cases h2 : s.currentEdgeKind a2.edge
      · rfl
      · simp [h1, h2] at hkind
      · simp [h1, h2] at hkind
      · simp only [h1, h2, Option.map_some, Option.some.injEq] at hkind
        exact congrArg some (f.injective _ _ hkind)
    have hsome0 : s.currentEdgeKind a1.edge ≠ none := by
      intro hnone
      rw [hnone] at hsome
      exact hsome rfl
    exact h.uniqueActiveEdge a1 ha1 a2 ha2 h1id h2id h1ret h2ret hsrc hdst hkind0 hsome0

theorem asOfG_mapLabels {L M : Type} (f : L → M) (s : State L) (atId : EventId) :
    asOfG (s.mapLabels f) atId = (asOfG s atId).mapLabels f := by
  simp only [asOfG, State.mapLabels, List.filter_map]
  rfl

theorem step_relabel {M : Type} [DecidableEq M] [KindLabel M]
    (f : LabelMap KindName M) (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    stepG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) =
      (step s ts op).map (State.mapLabels f.toFun) := by
  rw [stepG_mapLabels, stepG_eq]

theorem stepFacts_relabel {M : Type} [DecidableEq M] [KindLabel M]
    (f : LabelMap KindName M) (s : State KindName) (h : Inv s) (ts : Timestamp) (op : Op KindName) :
    stepG (s.mapLabels f.toFun) ts (op.mapLabels f.toFun) =
      (stepFacts s ts op).map (State.mapLabels f.toFun) := by
  rw [stepFacts_eq_step s h ts op, step_relabel]

theorem reachable_relabel {M : Type} [DecidableEq M] [KindLabel M]
    (f : LabelMap KindName M) (s : State KindName) (h : Reachable s) :
    ReachableG (s.mapLabels f.toFun) :=
  reachableG_mapLabels f s ((reachableG_iff s).mpr h)

theorem inv_relabel {M : Type} [DecidableEq M] [KindLabel M]
    (f : LabelMap KindName M) (s : State KindName) (h : Inv s) :
    InvG (s.mapLabels f.toFun) :=
  invG_mapLabels f s ((invG_iff s).mpr h)

theorem asOf_relabel {M : Type} [DecidableEq M] [KindLabel M]
    (f : LabelMap KindName M) (s : State KindName) (atId : EventId) :
    asOfG (s.mapLabels f.toFun) atId = (asOf s atId).mapLabels f.toFun :=
  asOfG_mapLabels f.toFun s atId

end RevisedAlgebra
