import R4Replay
set_option linter.unusedSimpArgs false

namespace RevisedAlgebra

def asOf (s : Store) (atId : EventId) : Store :=
  { events := s.events.filter fun e => decide (e.id.toNat ≤ atId.toNat)
    kinds := s.kinds.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
    graph :=
      { nodes := s.graph.nodes.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
        edges := s.graph.edges.filter fun r => decide (r.eventId.toNat ≤ atId.toNat)
        claims := s.graph.claims.filter fun r => decide (r.eventId.toNat ≤ atId.toNat) } }

structure NodeView where
  node : NodeId
  kind : KindName
  value : Option String
  deriving DecidableEq, Repr

structure EdgeView where
  edge : EdgeId
  src : NodeId
  dst : NodeId
  kind : KindName
  deriving DecidableEq, Repr

def kindsOf (s : Store) : List KindName := activeKinds s

def nodeView (g : Graph KindName) (n : NodeId) : Option NodeView :=
  match g.nodes.find? fun r => r.node == n with
  | some ⟨_, _, .labeled k v⟩ => some ⟨n, k, v⟩
  | _ => none

def activeNodes (s : Store) : List NodeView :=
  (s.graph.nodes.filter fun r => r.eventId == r.node).reverse.filterMap fun r =>
    nodeView s.graph r.node

def nodeLive (g : Graph KindName) (n : NodeId) : Bool := g.nodeKnown n && !g.nodeRetired n

def edgeView (g : Graph KindName) (e : EdgeId) : Option EdgeView :=
  match g.edges.find? fun r => r.edge == e with
  | some ⟨_, _, a, b, .linked k⟩ =>
    if nodeLive g a && nodeLive g b then some ⟨e, a, b, k⟩ else none
  | _ => none

def activeEdges (s : Store) : List EdgeView :=
  (s.graph.edges.filter fun r => r.eventId == r.edge).reverse.filterMap fun r =>
    edgeView s.graph r.edge

def activeClaims (s : Store) (ts : Timestamp) : List ClaimRow :=
  (s.graph.claims.filter fun r =>
    r.status == .leased && !s.graph.claimRetired r.claim && decide (ts < r.expiresAt)).reverse

structure Observation where
  kinds : List KindName
  nodes : List NodeView
  edges : List EdgeView
  claims : List ClaimRow
  deriving DecidableEq, Repr

def observe (s : Store) (ts : Timestamp) : Observation :=
  ⟨kindsOf s, activeNodes s, activeEdges s, activeClaims s ts⟩

def EdgeLive (g : Graph KindName) (e : EdgeId) : Prop := EdgeListed g e ∧ ¬ EdgeGone g e

def LatestNode (g : Graph KindName) (r : NodeRow KindName) : Prop :=
  r ∈ g.nodes ∧ ∀ q ∈ g.nodes, q.node = r.node → q.eventId.toNat ≤ r.eventId.toNat

def LatestEdge (g : Graph KindName) (r : EdgeRow KindName) : Prop :=
  r ∈ g.edges ∧ ∀ q ∈ g.edges, q.edge = r.edge → q.eventId.toNat ≤ r.eventId.toNat

structure RowsSorted (s : Store) : Prop where
  nodes : s.graph.nodes.Pairwise fun newer older => older.eventId.toNat < newer.eventId.toNat
  edges : s.graph.edges.Pairwise fun newer older => older.eventId.toNat < newer.eventId.toNat
  claims : s.graph.claims.Pairwise fun newer older => older.eventId.toNat ≤ newer.eventId.toNat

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
      (asOf s a).graph.nodes.Sublist (asOf s b).graph.nodes ∧
      (asOf s a).graph.edges.Sublist (asOf s b).graph.edges ∧
      (asOf s a).graph.claims.Sublist (asOf s b).graph.claims := by
  rw [← (asOf_asOf s a b h).1]
  exact ⟨List.filter_sublist, List.filter_sublist, List.filter_sublist, List.filter_sublist,
    List.filter_sublist⟩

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
  have h3 : s.graph.nodes.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.graph.nodes :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.nodeIds r hr).2 late)
  have h4 : s.graph.edges.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) = s.graph.edges :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.edgeIds r hr).2 late)
  have h5 : s.graph.claims.filter (fun r => decide (r.eventId.toNat ≤ atId.toNat)) =
      s.graph.claims :=
    List.filter_eq_self.mpr fun r hr => decide_eq_true (Nat.le_trans (h.claimIds r hr).2 late)
  simp only [asOf, h1, h2, h3, h4, h5]

theorem asOf_lastId (s : Store) (h : Inv s) : asOf s s.lastId = s :=
  asOf_full s h s.lastId (Nat.le_refl _)

theorem asOf_zero (s : Store) (h : Inv s) : asOf s 0 = ⟨[], [], [], [], []⟩ := by
  have z : (0 : UInt64).toNat = 0 := rfl
  have h1 : s.events.filter (fun e => decide (e.id.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun e he => by
      have := (event_id_bound s h e he).1; simp [z]; omega
  have h2 : s.kinds.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.kindIds r hr).1; simp [z]; omega
  have h3 : s.graph.nodes.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.nodeIds r hr).1; simp [z]; omega
  have h4 : s.graph.edges.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.edgeIds r hr).1; simp [z]; omega
  have h5 : s.graph.claims.filter (fun r => decide (r.eventId.toNat ≤ (0 : UInt64).toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by have := (h.claimIds r hr).1; simp [z]; omega
  simp only [asOf, h1, h2, h3, h4, h5]

theorem step_next_id (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') : (s.lastId + 1).toNat = s.lastId.toNat + 1 :=
  nextId_toNat s ((step_ok_iff _ _ _ _).mp hs).1.idFree

theorem asOf_step (s s' : Store) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (atId : EventId) (early : atId.toNat ≤ s.lastId.toNat) :
    asOf s' atId = asOf s atId := by
  have next := step_next_id s s' ts op hs
  obtain ⟨ks, ns, es, cs, h1, h2, h3, h4, h5, k, n, e, c, _⟩ := step_appends s s' ts op hs
  have drop {α : Type} (l : List α) (f : α → EventId) (hl : ∀ r ∈ l, f r = s.lastId + 1) :
      l.filter (fun r => decide ((f r).toNat ≤ atId.toNat)) = [] :=
    List.filter_eq_nil_iff.mpr fun r hr => by rw [hl r hr, next]; simp; omega
  have he : ¬ (s.lastId + 1).toNat ≤ atId.toNat := by omega
  simp only [asOf, h1, h2, h3, h4, h5, List.filter_append, List.filter_cons, he, decide_false,
    drop ks KindRow.eventId k, drop ns NodeRow.eventId n, drop es EdgeRow.eventId e,
    drop cs ClaimRow.eventId c, List.nil_append, Bool.false_eq_true, ite_false]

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
        obtain ⟨_, _, _, _, h1, _⟩ := step_appends s s' ts op accepted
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

theorem fact_life_live (known retired : Bool) :
    (if known then some (lifeOf retired) else none) = some .live ↔
      known = true ∧ retired = false := by
  cases known <;> cases retired <;> simp [lifeOf]

theorem kindsOf_facts (s : Store) (h : Inv s) (k : KindName) :
    k ∈ kindsOf s ↔ (facts s).kind k = some .live := by
  rw [kindsOf_iff s h]
  simp only [facts, fact_life_live, KindActive, kindKnown_iff,
    not_iff_false (kindRetired_iff s.kinds k)]

theorem kindsOf_nodup (s : Store) (h : Inv s) : (kindsOf s).Nodup := by
  unfold kindsOf activeKinds
  rw [List.Nodup, List.pairwise_reverse, List.pairwise_map, List.pairwise_filter]
  refine h.kindLife.imp ?_
  intro a b hab ha _ same
  have := (hab same.symm).1
  simp [this] at ha

theorem step_rows_sorted (s s' : Store) (inv : Inv s) (sorted : RowsSorted s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') : RowsSorted s' := by
  have next := step_next_id s s' ts op hs
  obtain ⟨-, rfl⟩ := (step_ok_iff _ _ _ _).mp hs
  have n : ∀ r ∈ s.graph.nodes, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (inv.nodeIds r hr).2; omega
  have e : ∀ r ∈ s.graph.edges, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (inv.edgeIds r hr).2; omega
  have c : ∀ r ∈ s.graph.claims, r.eventId.toNat ≤ (s.lastId + 1).toNat := fun r hr => by
    have := (inv.claimIds r hr).2; omega
  cases op with
  | addKind k => exact ⟨sorted.nodes, sorted.edges, sorted.claims⟩
  | retireKind k => exact ⟨sorted.nodes, sorted.edges, sorted.claims⟩
  | createNode k v => exact ⟨List.pairwise_cons.mpr ⟨n, sorted.nodes⟩, sorted.edges, sorted.claims⟩
  | labelNode m k v => exact ⟨List.pairwise_cons.mpr ⟨n, sorted.nodes⟩, sorted.edges, sorted.claims⟩
  | retireNode m => exact ⟨List.pairwise_cons.mpr ⟨n, sorted.nodes⟩, sorted.edges, sorted.claims⟩
  | createEdge a b k => exact ⟨sorted.nodes, List.pairwise_cons.mpr ⟨e, sorted.edges⟩, sorted.claims⟩
  | labelEdge x k =>
    simp only [apply, applyGraph]
    split
    · exact ⟨sorted.nodes, sorted.edges, sorted.claims⟩
    · exact ⟨sorted.nodes, List.pairwise_cons.mpr ⟨e, sorted.edges⟩, sorted.claims⟩
  | retireEdge x =>
    simp only [apply, applyGraph]
    split
    · exact ⟨sorted.nodes, sorted.edges, sorted.claims⟩
    · exact ⟨sorted.nodes, List.pairwise_cons.mpr ⟨e, sorted.edges⟩, sorted.claims⟩
  | acquireClaim m h x =>
    exact ⟨sorted.nodes, sorted.edges, List.pairwise_cons.mpr ⟨c, sorted.claims⟩⟩
  | retireClaim x =>
    simp only [apply, applyGraph]
    split
    · exact ⟨sorted.nodes, sorted.edges, sorted.claims⟩
    · exact ⟨sorted.nodes, sorted.edges, List.pairwise_cons.mpr ⟨c, sorted.claims⟩⟩
  | transferClaim o h x =>
    simp only [apply, applyGraph]
    split
    · exact ⟨sorted.nodes, sorted.edges, sorted.claims⟩
    · refine ⟨sorted.nodes, sorted.edges, List.pairwise_cons.mpr ⟨?_,
        List.pairwise_cons.mpr ⟨c, sorted.claims⟩⟩⟩
      intro r hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact Nat.le_refl _
      · exact c r hr

theorem rows_sorted (s : Store) (h : Reachable s) : RowsSorted s := by
  induction h with
  | genesis t0 => exact ⟨.nil, .nil, .nil⟩
  | step s s' ts op before accepted ih =>
    exact step_rows_sorted s s' (reachable_inv s before) ih ts op accepted

theorem find_latest {α : Type} (key id : α → UInt64) (l : List α)
    (sorted : l.Pairwise fun newer older => (id older).toNat < (id newer).toNat) (r : α) :
    l.find? (fun q => key q == key r) = some r ↔
      r ∈ l ∧ ∀ q ∈ l, key q = key r → (id q).toNat ≤ (id r).toNat := by
  induction l with
  | nil => simp
  | cons x xs ih =>
    have hx := List.pairwise_cons.mp sorted
    rw [List.find?_cons]
    by_cases hk : key x = key r
    · simp only [hk, beq_self_eq_true, Option.some.injEq]
      constructor
      · rintro rfl
        refine ⟨by simp, fun q hq _ => ?_⟩
        rcases List.mem_cons.mp hq with rfl | hq
        · exact Nat.le_refl _
        · exact Nat.le_of_lt (hx.1 q hq)
      · rintro ⟨hr, hq⟩
        rcases List.mem_cons.mp hr with rfl | hr
        · rfl
        · have h1 := hx.1 r hr
          have h2 := hq x (by simp) hk
          omega
    · have hb : (key x == key r) = false := by simpa using hk
      simp only [hb, ih hx.2]
      constructor
      · rintro ⟨h1, h2⟩
        refine ⟨by simp [h1], fun q hq he => ?_⟩
        rcases List.mem_cons.mp hq with rfl | hq
        · exact absurd he hk
        · exact h2 q hq he
      · rintro ⟨h1, h2⟩
        rcases List.mem_cons.mp h1 with rfl | h1
        · exact absurd rfl hk
        · exact ⟨h1, fun q hq => h2 q (by simp [hq])⟩

theorem latest_node_live (s : Store) (h : Reachable s) (r : NodeRow KindName)
    (latest : LatestNode s.graph r) (live : r.entry ≠ .retired) : NodeLive s.graph r.node := by
  refine ⟨⟨r, latest.1, rfl⟩, ?_⟩
  rintro ⟨q, hq, hn, he⟩
  rcases pairwise_split ((reachable_inv s h).nodeLife.and (rows_sorted s h).nodes) latest.1 hq
    with rfl | p | p
  · exact live he
  · exact p.1 hn.symm he
  · have := latest.2 q hq hn
    omega

theorem latest_edge_live (s : Store) (h : Reachable s) (r : EdgeRow KindName)
    (latest : LatestEdge s.graph r) (live : r.entry ≠ .retired) : EdgeLive s.graph r.edge := by
  refine ⟨⟨r, latest.1, rfl⟩, ?_⟩
  rintro ⟨q, hq, hn, he⟩
  rcases pairwise_split ((reachable_inv s h).edgeLife.and (rows_sorted s h).edges) latest.1 hq
    with rfl | p | p
  · exact live he
  · exact (p.1 hn.symm).1 he
  · have := latest.2 q hq hn
    omega

theorem latest_node_exists (s : Store) (h : Reachable s) (n : NodeId)
    (listed : NodeListed s.graph n) : ∃ r, LatestNode s.graph r ∧ r.node = n := by
  obtain ⟨q, hq, hn⟩ := listed
  cases hf : s.graph.nodes.find? fun r => r.node == n with
  | none => exact absurd hn (by simpa using List.find?_eq_none.mp hf q hq)
  | some r =>
    have hr : r.node = n := by simpa using List.find?_some hf
    subst hr
    exact ⟨r, (find_latest NodeRow.node NodeRow.eventId _ (rows_sorted s h).nodes r).mp hf, rfl⟩

theorem latest_edge_exists (s : Store) (h : Reachable s) (e : EdgeId)
    (listed : EdgeListed s.graph e) : ∃ r, LatestEdge s.graph r ∧ r.edge = e := by
  obtain ⟨q, hq, hn⟩ := listed
  cases hf : s.graph.edges.find? fun r => r.edge == e with
  | none => exact absurd hn (by simpa using List.find?_eq_none.mp hf q hq)
  | some r =>
    have hr : r.edge = e := by simpa using List.find?_some hf
    subst hr
    exact ⟨r, (find_latest EdgeRow.edge EdgeRow.eventId _ (rows_sorted s h).edges r).mp hf, rfl⟩

theorem nodeView_some (s : Store) (h : Reachable s) (n : NodeId) (v : NodeView) :
    nodeView s.graph n = some v ↔
      v.node = n ∧ ∃ r, LatestNode s.graph r ∧ r.node = n ∧ r.entry = .labeled v.kind v.value := by
  have look (r : NodeRow KindName) :=
    find_latest NodeRow.node NodeRow.eventId _ (rows_sorted s h).nodes r
  constructor
  · intro hv
    unfold nodeView at hv
    split at hv
    · rename_i id m k x hf
      have hm : m = n := by simpa using List.find?_some hf
      subst hm
      cases hv
      exact ⟨rfl, _, (look ⟨id, m, .labeled k x⟩).mp hf, rfl, rfl⟩
    · cases hv
  · rintro ⟨h1, r, h2, rfl, h3⟩
    unfold nodeView
    rw [(look r).mpr h2]
    obtain ⟨id, m, entry⟩ := r
    obtain ⟨vn, vk, vv⟩ := v
    simp only at h1 h3 ⊢
    subst h1 h3
    rfl

theorem activeNodes_iff (s : Store) (h : Reachable s) (v : NodeView) :
    v ∈ activeNodes s ↔
      NodeLive s.graph v.node ∧
        ∃ r, LatestNode s.graph r ∧ r.node = v.node ∧ r.entry = .labeled v.kind v.value := by
  simp only [activeNodes, List.mem_filterMap, List.mem_reverse, List.mem_filter, beq_iff_eq]
  constructor
  · rintro ⟨b, _, hv⟩
    obtain ⟨h1, r, h2, h3, h4⟩ := (nodeView_some s h _ v).mp hv
    have := latest_node_live s h r h2 (by rw [h4]; simp)
    rw [h3, ← h1] at this
    exact ⟨this, r, h2, h3.trans h1.symm, h4⟩
  · rintro ⟨_, r, h2, h3, h4⟩
    obtain ⟨b, hb, h5, _, h6⟩ := (reachable_inv s h).nodeBorn r h2.1
    exact ⟨b, ⟨hb, h6⟩, (nodeView_some s h _ v).mpr ⟨(h5.trans h3).symm, r, h2, h5.symm, h4⟩⟩

theorem activeNodes_complete (s : Store) (h : Reachable s) (n : NodeId) :
    (∃ v ∈ activeNodes s, v.node = n) ↔ NodeLive s.graph n := by
  constructor
  · rintro ⟨v, hv, rfl⟩
    exact ((activeNodes_iff s h v).mp hv).1
  · intro live
    obtain ⟨r, h1, rfl⟩ := latest_node_exists s h n live.1
    cases he : r.entry with
    | retired => exact absurd ⟨r, h1.1, rfl, he⟩ live.2
    | labeled k v => exact ⟨⟨r.node, k, v⟩, (activeNodes_iff s h _).mpr ⟨live, r, h1, rfl, he⟩, rfl⟩

theorem activeNodes_facts (s : Store) (h : Reachable s) (n : NodeId) :
    (∃ v ∈ activeNodes s, v.node = n) ↔ (facts s).node n = some .live := by
  rw [activeNodes_complete s h]
  simp only [facts, fact_life_live, NodeLive, nodeKnown_iff,
    not_iff_false (nodeRetired_iff s.graph n)]

theorem nodeView_node (g : Graph KindName) (n : NodeId) (v : NodeView)
    (h : nodeView g n = some v) : v.node = n := by
  unfold nodeView at h
  split at h
  · cases h; rfl
  · cases h

theorem activeNodes_sorted (s : Store) (h : Reachable s) :
    (activeNodes s).Pairwise fun a b => a.node.toNat < b.node.toNat := by
  unfold activeNodes
  rw [List.pairwise_filterMap, List.pairwise_reverse, List.pairwise_filter]
  refine (rows_sorted s h).nodes.imp ?_
  intro newer older lt hn ho v hv w hw
  rw [nodeView_node _ _ _ hv, nodeView_node _ _ _ hw, ← beq_iff_eq.mp hn, ← beq_iff_eq.mp ho]
  exact lt

theorem nodeLive_iff (g : Graph KindName) (n : NodeId) : nodeLive g n = true ↔ NodeLive g n := by
  simp only [nodeLive, Bool.and_eq_true, Bool.not_eq_true', NodeLive, nodeKnown_iff,
    not_iff_false (nodeRetired_iff g n)]

theorem edgeView_some (s : Store) (h : Reachable s) (e : EdgeId) (v : EdgeView) :
    edgeView s.graph e = some v ↔
      v.edge = e ∧ NodeLive s.graph v.src ∧ NodeLive s.graph v.dst ∧
        ∃ r, LatestEdge s.graph r ∧ r.edge = e ∧ r.src = v.src ∧ r.dst = v.dst ∧
          r.entry = .linked v.kind := by
  have look (r : EdgeRow KindName) :=
    find_latest EdgeRow.edge EdgeRow.eventId _ (rows_sorted s h).edges r
  constructor
  · intro hv
    unfold edgeView at hv
    split at hv
    · rename_i id m a b k hf
      have hm : m = e := by simpa using List.find?_some hf
      subst hm
      split at hv
      · rename_i live
        rw [Bool.and_eq_true, nodeLive_iff, nodeLive_iff] at live
        cases hv
        exact ⟨rfl, live.1, live.2, _, (look ⟨id, m, a, b, .linked k⟩).mp hf, rfl, rfl, rfl, rfl⟩
      · cases hv
    · cases hv
  · rintro ⟨h1, ha, hb, r, h2, rfl, h3, h4, h5⟩
    unfold edgeView
    rw [(look r).mpr h2]
    obtain ⟨id, m, a, b, entry⟩ := r
    obtain ⟨ve, vs, vd, vk⟩ := v
    simp only at h1 h3 h4 h5 ha hb ⊢
    subst h1 h3 h4 h5
    simp only [(nodeLive_iff _ _).mpr ha, (nodeLive_iff _ _).mpr hb, Bool.and_self, ite_true]

theorem activeEdges_iff (s : Store) (h : Reachable s) (v : EdgeView) :
    v ∈ activeEdges s ↔
      EdgeLive s.graph v.edge ∧ NodeLive s.graph v.src ∧ NodeLive s.graph v.dst ∧
        ∃ r, LatestEdge s.graph r ∧ r.edge = v.edge ∧ r.src = v.src ∧ r.dst = v.dst ∧
          r.entry = .linked v.kind := by
  simp only [activeEdges, List.mem_filterMap, List.mem_reverse, List.mem_filter, beq_iff_eq]
  constructor
  · rintro ⟨b, _, hv⟩
    obtain ⟨h1, ha, hb, r, h2, h3, h4, h5, h6⟩ := (edgeView_some s h _ v).mp hv
    have := latest_edge_live s h r h2 (by rw [h6]; simp)
    rw [h3, ← h1] at this
    exact ⟨this, ha, hb, r, h2, h3.trans h1.symm, h4, h5, h6⟩
  · rintro ⟨_, ha, hb, r, h2, h3, h4, h5, h6⟩
    obtain ⟨b, hm, h7, _, h8⟩ := (reachable_inv s h).edgeBorn r h2.1
    exact ⟨b, ⟨hm, h8⟩, (edgeView_some s h _ v).mpr
      ⟨(h7.trans h3).symm, ha, hb, r, h2, h7.symm, h4, h5, h6⟩⟩

theorem activeEdges_complete (s : Store) (h : Reachable s) (row : EdgeRow KindName)
    (hr : row ∈ s.graph.edges) :
    (∃ v ∈ activeEdges s, v.edge = row.edge ∧ v.src = row.src ∧ v.dst = row.dst) ↔
      EdgeLive s.graph row.edge ∧ NodeLive s.graph row.src ∧ NodeLive s.graph row.dst := by
  constructor
  · rintro ⟨v, hv, h1, h2, h3⟩
    have := (activeEdges_iff s h v).mp hv
    rw [h1, h2, h3] at this
    exact ⟨this.1, this.2.1, this.2.2.1⟩
  · rintro ⟨live, ha, hb⟩
    obtain ⟨r, h1, h2⟩ := latest_edge_exists s h row.edge live.1
    have ends := edge_endpoints_fixed s (reachable_inv s h) r row h1.1 hr h2
    cases he : r.entry with
    | retired => exact absurd ⟨r, h1.1, h2, he⟩ live.2
    | linked k =>
      exact ⟨⟨row.edge, row.src, row.dst, k⟩, (activeEdges_iff s h _).mpr
        ⟨live, ha, hb, r, h1, h2, ends.1, ends.2, he⟩, rfl, rfl, rfl⟩

theorem retired_node_hides_edges (s : Store) (h : Reachable s) (n : NodeId)
    (gone : NodeGone s.graph n) : ∀ v ∈ activeEdges s, v.src ≠ n ∧ v.dst ≠ n := by
  intro v hv
  obtain ⟨_, ha, hb, _⟩ := (activeEdges_iff s h v).mp hv
  exact ⟨fun e => ha.2 (e ▸ gone), fun e => hb.2 (e ▸ gone)⟩

theorem activeEdges_facts (s : Store) (h : Reachable s) (e : EdgeId) (a b : NodeId) :
    (∃ v ∈ activeEdges s, v.edge = e ∧ v.src = a ∧ v.dst = b) ↔
      (facts s).edge e = some ⟨a, b, .live⟩ ∧ (facts s).node a = some .live ∧
        (facts s).node b = some .live := by
  have node (n : NodeId) : (facts s).node n = some .live ↔ NodeLive s.graph n := by
    rw [← activeNodes_facts s h, activeNodes_complete s h]
  have life : lifeOf (s.graph.edgeRetired e) = .live ↔ ¬ EdgeGone s.graph e := by
    rw [← not_iff_false (edgeRetired_iff s.graph e)]
    cases s.graph.edgeRetired e <;> simp [lifeOf]
  rw [node, node]
  constructor
  · rintro ⟨v, hv, rfl, rfl, rfl⟩
    obtain ⟨live, ha, hb, r, h1, h2, h3, h4, _⟩ := (activeEdges_iff s h v).mp hv
    refine ⟨?_, ha, hb⟩
    have hf := (find_latest EdgeRow.edge EdgeRow.eventId _ (rows_sorted s h).edges r).mpr h1
    rw [h2] at hf
    simp only [facts, hf, Option.map_some, h3, h4, life.mpr live.2]
  · rintro ⟨hf, ha, hb⟩
    simp only [facts, Option.map_eq_some_iff, EdgeFact.mk.injEq] at hf
    obtain ⟨r, hr, rfl, rfl, hl⟩ := hf
    have he : r.edge = e := by simpa using List.find?_some hr
    have hm := List.mem_of_find?_eq_some hr
    subst he
    exact (activeEdges_complete s h r hm).mpr ⟨⟨⟨r, hm, rfl⟩, life.mp hl⟩, ha, hb⟩

theorem edgeView_edge (g : Graph KindName) (e : EdgeId) (v : EdgeView)
    (h : edgeView g e = some v) : v.edge = e := by
  unfold edgeView at h
  split at h
  · split at h
    · cases h; rfl
    · cases h
  · cases h

theorem activeEdges_sorted (s : Store) (h : Reachable s) :
    (activeEdges s).Pairwise fun a b => a.edge.toNat < b.edge.toNat := by
  unfold activeEdges
  rw [List.pairwise_filterMap, List.pairwise_reverse, List.pairwise_filter]
  refine (rows_sorted s h).edges.imp ?_
  intro newer older lt hn ho v hv w hw
  rw [edgeView_edge _ _ _ hv, edgeView_edge _ _ _ hw, ← beq_iff_eq.mp hn, ← beq_iff_eq.mp ho]
  exact lt

theorem activeClaims_iff (s : Store) (ts : Timestamp) (r : ClaimRow) :
    r ∈ activeClaims s ts ↔ LiveLease s.graph ts r := by
  simp only [activeClaims, List.mem_reverse, List.mem_filter, Bool.and_eq_true, beq_iff_eq,
    Bool.not_eq_true', decide_eq_true_eq, LiveLease, not_iff_false (claimRetired_iff s.graph r.claim)]
  constructor
  · rintro ⟨h1, ⟨h2, h3⟩, h4⟩; exact ⟨h1, h2, h3, h4⟩
  · rintro ⟨h1, h2, h3, h4⟩; exact ⟨h1, ⟨h2, h3⟩, h4⟩

theorem activeClaims_one_per_node (s : Store) (h : Inv s) (ts : Timestamp)
    (now : s.lastTime ≤ ts) : (activeClaims s ts).Pairwise fun a b => a.node ≠ b.node := by
  unfold activeClaims
  rw [List.pairwise_reverse, List.pairwise_filter]
  refine h.oneLease.imp ?_
  intro newer older one hn ho same
  simp only [Bool.and_eq_true, beq_iff_eq, Bool.not_eq_true', decide_eq_true_eq,
    not_iff_false (claimRetired_iff s.graph _)] at hn ho
  rcases one hn.1.1 ho.1.1 same.symm with gone | past
  · exact ho.1.2 gone
  · exact absurd ho.2 (Int.not_lt.mpr (Int.le_trans past now))

theorem activeClaims_unique (s : Store) (h : Inv s) (ts : Timestamp) (now : s.lastTime ≤ ts)
    (a b : ClaimRow) (ha : a ∈ activeClaims s ts) (hb : b ∈ activeClaims s ts)
    (same : a.node = b.node) : a = b :=
  one_live_lease_per_node s h ts now a b ((activeClaims_iff s ts a).mp ha)
    ((activeClaims_iff s ts b).mp hb) same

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
    (∃ r ∈ activeClaims s ts, r.node = n) ↔ s.graph.nodeHeld n ts = true := by
  simp only [activeClaims_iff]
  cases hb : s.graph.nodeHeld n ts with
  | false =>
    have := (nodeHeld_iff s.graph n ts).mp hb
    simp only [Bool.false_eq_true, iff_false]
    rintro ⟨r, h1, h2⟩
    exact this r h1 h2
  | true =>
    simp only [iff_true]
    apply Classical.byContradiction
    intro none_
    have := (nodeHeld_iff s.graph n ts).mpr fun r h1 h2 => none_ ⟨r, h1, h2⟩
    rw [hb] at this
    cases this

theorem activeClaims_facts (s : Store) (h : Inv s) (ts : Timestamp) (r : ClaimRow) :
    r ∈ activeClaims s ts ↔
      (facts s).claim r.claim = some ⟨r, .live⟩ ∧ ts < r.expiresAt := by
  have life : lifeOf (s.graph.claimRetired r.claim) = .live ↔ ¬ ClaimGone s.graph r.claim := by
    rw [← not_iff_false (claimRetired_iff s.graph r.claim)]
    cases s.graph.claimRetired r.claim <;> simp [lifeOf]
  rw [activeClaims_iff]
  simp only [facts, Option.map_eq_some_iff, ClaimFact.mk.injEq]
  constructor
  · rintro ⟨h1, h2, h3, h4⟩
    refine ⟨⟨r, ?_, rfl, life.mpr h3⟩, h4⟩
    cases hl : s.graph.leaseOf r.claim with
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
  have named : s.graph.claims.Pairwise fun newer older =>
      (newer.status = .leased → newer.claim = newer.eventId) ∧
        (older.status = .leased → older.claim = older.eventId) :=
    List.pairwise_iff_forall_sublist.mpr fun {a b} hab =>
      ⟨inv.claimNamed a (hab.subset (by simp)), inv.claimNamed b (hab.subset (by simp))⟩
  refine ((inv.claimLife.and (rows_sorted s h).claims).and named).imp ?_
  intro newer older p hn ho
  simp only [Bool.and_eq_true, beq_iff_eq] at hn ho
  have e1 := p.2.1 hn.1.1
  have e2 := p.2.2 ho.1.1
  have different : newer.claim ≠ older.claim := fun same => by
    have := congrArg ClaimRow.status (p.1.1 same).2
    rw [hn.1.1] at this
    cases this
  have : older.claim.toNat ≠ newer.claim.toNat := fun e => different (UInt64.toNat_inj.mp e).symm
  have := p.1.2
  rw [e1, e2] at *
  omega

end RevisedAlgebra
