import R1Rules
set_option linter.unusedSimpArgs false

namespace RevisedAlgebra

def Op.kindTarget {L : Type} : Op L → Option L
  | .addKind k => some k
  | .retireKind k => some k
  | _ => none

def Op.nodeTarget {L : Type} (id : EventId) : Op L → Option NodeId
  | .createNode _ _ _ => some id
  | .setNodeKind n _ _ => some n
  | .unsetNodeKind n _ => some n
  | .retireNode n => some n
  | _ => none

def Op.edgeTarget {L : Type} (id : EventId) : Op L → Option EdgeId
  | .createEdge _ _ _ => some id
  | .labelEdge e _ => some e
  | .retireEdge e => some e
  | _ => none

def Op.claimTargets {L : Type} (id : EventId) : Op L → List ClaimId
  | .acquireClaim _ _ _ => [id]
  | .retireClaim c => [c]
  | .transferClaim o _ _ => [o, id]
  | _ => []

def Op.rowCount {L : Type} : Op L → Nat
  | .createNode _ _ _ => 2
  | .transferClaim _ _ _ => 2
  | _ => 1

theorem retired_kind_frozen (s s' : State KindName) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') (k : KindName) (gone : KindIs s.kinds k .retire) :
    s'.kinds.filter (·.kind == k) = s.kinds.filter (·.kind == k) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | addKind j _ fresh =>
    have : j ≠ k := by rintro rfl; exact fresh (listed_of_kindIs gone)
    simp [apply, applyKinds, this]
  | retireKind j _ active =>
    have : j ≠ k := by rintro rfl; exact active.2 gone
    simp [apply, applyKinds, this]
  | _ => rfl

theorem leaseOf_some' {s : State KindName} {c : ClaimId} {old : ClaimRow}
    (h : s.leaseOf c = some old) : old ∈ s.claims ∧ old.claim = c ∧ old.status = .leased :=
  leaseOf_some h

theorem one_live_lease_per_node (s : State KindName) (h : Inv s) (ts : Timestamp)
    (now : s.lastTime ≤ ts) (r₁ r₂ : ClaimRow) (h₁ : LiveLease s ts r₁)
    (h₂ : LiveLease s ts r₂) (same : r₁.node = r₂.node) : r₁ = r₂ := by
  rcases pairwise_split h.oneLease h₁.1 h₂.1 with e | hr | hr
  · exact e
  · rcases hr h₁.2.1 h₂.2.1 same with g | g
    · exact absurd g h₂.2.2.1
    · exact absurd h₂.2.2.2 (Int.not_lt.mpr (Int.le_trans g now))
  · rcases hr h₂.2.1 h₁.2.1 same.symm with g | g
    · exact absurd g h₁.2.2.1
    · exact absurd h₁.2.2.2 (Int.not_lt.mpr (Int.le_trans g now))

theorem edge_endpoints_fixed (s : State KindName) (h : Inv s) (r₁ r₂ : EdgeRow KindName)
    (h₁ : r₁ ∈ s.edges) (h₂ : r₂ ∈ s.edges) (same : r₁.edge = r₂.edge) :
    r₁.src = r₂.src ∧ r₁.dst = r₂.dst :=
  edge_ends_of_same s h h₁ h₂ same

theorem lease_row_unique (s : State KindName) (h : Inv s) (r₁ r₂ : ClaimRow)
    (h₁ : r₁ ∈ s.claims) (h₂ : r₂ ∈ s.claims) (same : r₁.claim = r₂.claim)
    (l₁ : r₁.status = .leased) (l₂ : r₂.status = .leased) : r₁ = r₂ := by
  rcases pairwise_split h.claimLife h₁ h₂ with e | hr | hr
  · exact e
  · have := (hr same).2; rw [this] at l₁; simp [retiredRow] at l₁
  · have := (hr same.symm).2; rw [this] at l₂; simp [retiredRow] at l₂

theorem node_id_is_event_id (s : State KindName) (h : Inv s) (n : NodeId)
    (listed : NodeListed s n) :
    ∃ r ∈ s.nodes, r.node = n ∧ r.eventId = n ∧ r.action ≠ .retire := by
  obtain ⟨r, hr, rfl⟩ := listed
  obtain ⟨b, hb, hn, live, he⟩ := h.nodeBorn r hr
  exact ⟨b, hb, hn, he.trans hn, live⟩

theorem edge_id_is_event_id (s : State KindName) (h : Inv s) (e : EdgeId)
    (listed : EdgeListed s e) :
    ∃ r ∈ s.edges, r.edge = e ∧ r.eventId = e ∧ r.entry ≠ .retired := by
  obtain ⟨r, hr, rfl⟩ := listed
  obtain ⟨b, hb, hn, live, he⟩ := h.edgeBorn r hr
  exact ⟨b, hb, hn, he.trans hn, live⟩

theorem claim_id_is_event_id (s : State KindName) (h : Inv s) (c : ClaimId)
    (listed : ClaimListed s c) :
    ∃ r ∈ s.claims, r.claim = c ∧ r.eventId = c ∧ r.status = .leased := by
  obtain ⟨r, hr, rfl⟩ := listed
  obtain ⟨b, hb, hc, live⟩ := h.claimBorn r hr
  exact ⟨b, hb, hc, (h.claimNamed b hb live).symm.trans hc, live⟩

theorem step_appends (s s' : State KindName) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') :
    ∃ ks ns nks es cs,
      s'.events = ⟨s.lastId + 1, ts⟩ :: s.events ∧
      s'.kinds = ks ++ s.kinds ∧ s'.nodes = ns ++ s.nodes ∧
      s'.nodeKinds = nks ++ s.nodeKinds ∧
      s'.edges = es ++ s.edges ∧ s'.claims = cs ++ s.claims ∧
      (∀ r ∈ ks, r.eventId = s.lastId + 1) ∧ (∀ r ∈ ns, r.eventId = s.lastId + 1) ∧
      (∀ r ∈ nks, r.eventId = s.lastId + 1) ∧
      (∀ r ∈ es, r.eventId = s.lastId + 1) ∧ (∀ r ∈ cs, r.eventId = s.lastId + 1) ∧
      ks.length + ns.length + nks.length + es.length + cs.length = op.rowCount := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | addKind k _ _ =>
    exact ⟨[_], [], [], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | retireKind k _ _ =>
    exact ⟨[_], [], [], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | createNode key k v _ _ _ =>
    exact ⟨[], [_], [_], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | setNodeKind n k v _ _ =>
    exact ⟨[], [], [_], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | unsetNodeKind n k _ _ =>
    exact ⟨[], [], [_], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | retireNode n _ =>
    exact ⟨[], [_], [], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | createEdge a b k _ _ _ _ =>
    exact ⟨[], [], [], [_], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | labelEdge e k a b _ ends _ _ _ _ =>
    exact ⟨[], [], [], [⟨s.lastId + 1, e, a, b, .linked k⟩], [], rfl, rfl, rfl, rfl,
      by simp [apply, applyEdges, ends], rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | retireEdge e listed _ =>
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    exact ⟨[], [], [], [⟨s.lastId + 1, e, a, b, .retired⟩], [], rfl, rfl, rfl, rfl,
      by simp [apply, applyEdges, ends], rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | acquireClaim n h x _ _ _ =>
    exact ⟨[], [], [], [], [_], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp, rfl⟩
  | retireClaim c old lease _ =>
    exact ⟨[], [], [], [], [retiredRow (s.lastId + 1) old], rfl, rfl, rfl, rfl, rfl,
      by simp [apply, applyClaims, lease], by simp, by simp, by simp, by simp, by simp [retiredRow], rfl⟩
  | transferClaim o h x old lease _ _ _ _ =>
    exact ⟨[], [], [], [], [⟨s.lastId + 1, s.lastId + 1, old.node, h, .leased, x⟩,
      retiredRow (s.lastId + 1) old], rfl, rfl, rfl, rfl, rfl,
      by simp [apply, applyClaims, lease], by simp, by simp, by simp, by simp, by simp [retiredRow], rfl⟩

theorem retired_node_frozen (s s' : State KindName) (inv : Inv s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') (n : NodeId) (gone : NodeGone s n) :
    s'.nodes.filter (·.node == n) = s.nodes.filter (·.node == n) ∧
      s'.nodeKinds.filter (·.node == n) = s.nodeKinds.filter (·.node == n) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | createNode key k v _ _ _ =>
    have : s.lastId + 1 ≠ n := by
      rintro rfl
      obtain ⟨r, hr, hn, _⟩ := gone
      exact (next_id_fresh s inv hv.idFree).1 ⟨r, hr, hn⟩
    simp [apply, applyNodes, applyNodeKinds, this]
  | setNodeKind m k v _ live =>
    have : m ≠ n := by rintro rfl; exact live.2 gone
    simp [apply, applyNodes, applyNodeKinds, this]
  | unsetNodeKind m k live _ =>
    have : m ≠ n := by rintro rfl; exact live.2 gone
    simp [apply, applyNodes, applyNodeKinds, this]
  | retireNode m live =>
    have : m ≠ n := by rintro rfl; exact live.2 gone
    simp [apply, applyNodes, applyNodeKinds, this]
  | labelEdge e k a b _ ends _ _ _ _ => simp [apply, applyNodes, applyNodeKinds]
  | retireEdge e listed _ =>
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    simp [apply, applyNodes, applyNodeKinds]
  | retireClaim c old lease _ => simp [apply, applyNodes, applyNodeKinds]
  | transferClaim o h x old lease _ _ _ _ => simp [apply, applyNodes, applyNodeKinds]
  | _ => simp [apply, applyNodes, applyNodeKinds]

theorem retired_edge_frozen (s s' : State KindName) (inv : Inv s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') (e : EdgeId) (gone : EdgeGone s e) :
    s'.edges.filter (·.edge == e) = s.edges.filter (·.edge == e) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | createEdge a b k _ _ _ _ =>
    have : s.lastId + 1 ≠ e := by
      rintro rfl
      obtain ⟨r, hr, hn, _⟩ := gone
      exact (next_id_fresh s inv hv.idFree).2.1 ⟨r, hr, hn⟩
    simp [apply, applyEdges, this]
  | labelEdge m k a b _ ends open_ _ _ _ =>
    have : m ≠ e := by rintro rfl; exact open_ gone
    simp [apply, applyEdges, ends, this]
  | retireEdge m listed open_ =>
    have : m ≠ e := by rintro rfl; exact open_ gone
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    simp [apply, applyEdges, ends, this]
  | retireClaim c old lease _ => simp [apply, applyEdges]
  | transferClaim o h x old lease _ _ _ _ => simp [apply, applyEdges]
  | _ => rfl

theorem retired_claim_frozen (s s' : State KindName) (inv : Inv s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') (c : ClaimId) (gone : ClaimGone s c) :
    s'.claims.filter (·.claim == c) = s.claims.filter (·.claim == c) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  have listed : ClaimListed s c := by
    obtain ⟨r, hr, hc, _⟩ := gone
    exact ⟨r, hr, hc⟩
  have fresh := (next_id_fresh s inv hv.idFree).2.2
  cases hv.rule with
  | labelEdge e k a b _ ends _ _ _ _ => simp [apply, applyClaims]
  | retireEdge e known _ =>
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed known
    simp [apply, applyClaims]
  | acquireClaim n h x _ _ _ =>
    have : s.lastId + 1 ≠ c := by rintro rfl; exact fresh listed
    simp [apply, applyClaims, this]
  | retireClaim m old lease open_ =>
    have : m ≠ c := by rintro rfl; exact open_ gone
    have h2 := (leaseOf_some lease).2.1
    simp [apply, applyClaims, lease, retiredRow, h2, this]
  | transferClaim o h x old lease open_ _ _ _ =>
    have a : o ≠ c := by rintro rfl; exact open_ gone
    have b : s.lastId + 1 ≠ c := by rintro rfl; exact fresh listed
    have h2 := (leaseOf_some lease).2.1
    simp [apply, applyClaims, lease, retiredRow, h2, a, b]
  | _ => rfl

theorem lease_id_is_event_id (s : State KindName) (h : Inv s) (r : ClaimRow)
    (hr : r ∈ s.claims) (lease : r.status = .leased) : r.claim = r.eventId :=
  h.claimNamed r hr lease

structure TablesApart (s : State KindName) : Prop where
  nodeEdge : ∀ a ∈ s.nodes, ∀ b ∈ s.edges, a.eventId ≠ b.eventId
  nodeClaim : ∀ a ∈ s.nodes, ∀ b ∈ s.claims, a.eventId ≠ b.eventId
  edgeClaim : ∀ a ∈ s.edges, ∀ b ∈ s.claims, a.eventId ≠ b.eventId

theorem step_one_table (s s' : State KindName) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') :
    (s'.edges = s.edges ∧ s'.claims = s.claims) ∨
      (s'.nodes = s.nodes ∧ s'.nodeKinds = s.nodeKinds ∧ s'.claims = s.claims) ∨
      (s'.nodes = s.nodes ∧ s'.nodeKinds = s.nodeKinds ∧ s'.edges = s.edges) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | createNode _ _ _ _ _ _ => exact .inl ⟨rfl, rfl⟩
  | setNodeKind _ _ _ _ _ => exact .inl ⟨rfl, rfl⟩
  | unsetNodeKind _ _ _ _ => exact .inl ⟨rfl, rfl⟩
  | retireNode _ _ => exact .inl ⟨rfl, rfl⟩
  | createEdge _ _ _ _ _ _ _ => exact .inr (.inl ⟨rfl, rfl, rfl⟩)
  | labelEdge _ _ _ _ _ ends _ _ _ _ =>
    exact .inr (.inl (by simp [apply, applyNodes, applyNodeKinds, applyEdges, applyClaims, ends]))
  | retireEdge _ listed _ =>
    obtain ⟨_, _, ends⟩ := edgeEndpoints_of_listed listed
    exact .inr (.inl (by simp [apply, applyNodes, applyNodeKinds, applyEdges, applyClaims, ends]))
  | acquireClaim _ _ _ _ _ _ => exact .inr (.inr ⟨rfl, rfl, rfl⟩)
  | retireClaim _ _ lease _ =>
    exact .inr (.inr (by simp [apply, applyNodes, applyNodeKinds, applyEdges, applyClaims, lease]))
  | transferClaim _ _ _ _ lease _ _ _ _ =>
    exact .inr (.inr (by simp [apply, applyNodes, applyNodeKinds, applyEdges, applyClaims, lease]))
  | addKind _ _ _ => exact .inl ⟨rfl, rfl⟩
  | retireKind _ _ _ => exact .inl ⟨rfl, rfl⟩

theorem step_apart (s s' : State KindName) (inv : Inv s) (apart : TablesApart s) (ts : Timestamp)
    (op : Op KindName) (hs : step s ts op = .ok s') : TablesApart s' := by
  have room := ((step_ok_iff s s' ts op).mp hs).1.idFree
  have next := nextId_toNat s room
  have old : ∀ id : EventId, id.toNat ≤ s.lastId.toNat → s.lastId + 1 ≠ id := by
    rintro id low rfl
    omega
  have nI := fun r hr => old _ (inv.nodeIds r hr).2
  have eI := fun r hr => old _ (inv.edgeIds r hr).2
  have cI := fun r hr => old _ (inv.claimIds r hr).2
  obtain ⟨_, ns, _, es, cs, _, _, hn, _, he, hc, _, hns, _, hes, hcs, _⟩ :=
    step_appends s s' ts op hs
  have nN : ∀ r ∈ s'.nodes, r.eventId = s.lastId + 1 ∨ r ∈ s.nodes := by
    rw [hn]; exact fun r hr => (List.mem_append.mp hr).imp (hns r) id
  have eN : ∀ r ∈ s'.edges, r.eventId = s.lastId + 1 ∨ r ∈ s.edges := by
    rw [he]; exact fun r hr => (List.mem_append.mp hr).imp (hes r) id
  have cN : ∀ r ∈ s'.claims, r.eventId = s.lastId + 1 ∨ r ∈ s.claims := by
    rw [hc]; exact fun r hr => (List.mem_append.mp hr).imp (hcs r) id
  rcases step_one_table s s' ts op hs with ⟨h1, h2⟩ | ⟨h1, _, h2⟩ | ⟨h1, _, h2⟩
  · refine ⟨?_, ?_, fun a ha b hb => apart.edgeClaim a (h1 ▸ ha) b (h2 ▸ hb)⟩
    · intro a ha b hb
      rw [h1] at hb
      rcases nN a ha with e | ha
      · rw [e]; exact eI b hb
      · exact apart.nodeEdge a ha b hb
    · intro a ha b hb
      rw [h2] at hb
      rcases nN a ha with e | ha
      · rw [e]; exact cI b hb
      · exact apart.nodeClaim a ha b hb
  · refine ⟨?_, fun a ha b hb => apart.nodeClaim a (h1 ▸ ha) b (h2 ▸ hb), ?_⟩
    · intro a ha b hb
      rw [h1] at ha
      rcases eN b hb with e | hb
      · rw [e]; exact (nI a ha).symm
      · exact apart.nodeEdge a ha b hb
    · intro a ha b hb
      rw [h2] at hb
      rcases eN a ha with e | ha
      · rw [e]; exact cI b hb
      · exact apart.edgeClaim a ha b hb
  · refine ⟨fun a ha b hb => apart.nodeEdge a (h1 ▸ ha) b (h2 ▸ hb), ?_, ?_⟩
    · intro a ha b hb
      rw [h1] at ha
      rcases cN b hb with e | hb
      · rw [e]; exact (nI a ha).symm
      · exact apart.nodeClaim a ha b hb
    · intro a ha b hb
      rw [h2] at ha
      rcases cN b hb with e | hb
      · rw [e]; exact (eI a ha).symm
      · exact apart.edgeClaim a ha b hb

theorem reachable_apart (s : State KindName) (h : Reachable s) : TablesApart s := by
  induction h with
  | genesis t0 => constructor <;> simp [genesis]
  | step s s' ts op before accepted ih =>
    exact step_apart s s' (reachable_inv s before) ih ts op accepted

theorem id_names_one_entity (s : State KindName) (h : Reachable s) (id : UInt64) :
    ¬ (NodeListed s id ∧ EdgeListed s id) ∧
      ¬ (NodeListed s id ∧ ClaimListed s id) ∧
      ¬ (EdgeListed s id ∧ ClaimListed s id) := by
  have inv := reachable_inv s h
  have apart := reachable_apart s h
  refine ⟨?_, ?_, ?_⟩ <;> rintro ⟨x, y⟩
  · obtain ⟨a, ha, _, ea, _⟩ := node_id_is_event_id s inv id x
    obtain ⟨b, hb, _, eb, _⟩ := edge_id_is_event_id s inv id y
    exact apart.nodeEdge a ha b hb (ea.trans eb.symm)
  · obtain ⟨a, ha, _, ea, _⟩ := node_id_is_event_id s inv id x
    obtain ⟨b, hb, _, eb, _⟩ := claim_id_is_event_id s inv id y
    exact apart.nodeClaim a ha b hb (ea.trans eb.symm)
  · obtain ⟨a, ha, _, ea, _⟩ := edge_id_is_event_id s inv id x
    obtain ⟨b, hb, _, eb, _⟩ := claim_id_is_event_id s inv id y
    exact apart.edgeClaim a ha b hb (ea.trans eb.symm)

theorem step_changes_only_target (s s' : State KindName) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') :
    (∀ k, op.kindTarget ≠ some k →
      s'.kinds.filter (·.kind == k) = s.kinds.filter (·.kind == k)) ∧
    (∀ n, op.nodeTarget (s.lastId + 1) ≠ some n →
      s'.nodes.filter (·.node == n) = s.nodes.filter (·.node == n) ∧
        s'.nodeKinds.filter (·.node == n) = s.nodeKinds.filter (·.node == n)) ∧
    (∀ e, op.edgeTarget (s.lastId + 1) ≠ some e →
      s'.edges.filter (·.edge == e) = s.edges.filter (·.edge == e)) ∧
    (∀ c, c ∉ op.claimTargets (s.lastId + 1) →
      s'.claims.filter (·.claim == c) = s.claims.filter (·.claim == c)) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | createNode key k v _ _ _ =>
    refine ⟨fun _ _ => rfl, fun n hn => ?_, fun _ _ => rfl, fun _ _ => rfl⟩
    have : s.lastId + 1 ≠ n := fun h => hn (congrArg some h)
    simp [apply, applyNodes, applyNodeKinds, this]
  | setNodeKind m k v _ _ =>
    refine ⟨fun _ _ => rfl, fun n hn => ?_, fun _ _ => rfl, fun _ _ => rfl⟩
    have : m ≠ n := fun h => hn (congrArg some h)
    simp [apply, applyNodes, applyNodeKinds, this]
  | unsetNodeKind m k _ _ =>
    refine ⟨fun _ _ => rfl, fun n hn => ?_, fun _ _ => rfl, fun _ _ => rfl⟩
    have : m ≠ n := fun h => hn (congrArg some h)
    simp [apply, applyNodes, applyNodeKinds, this]
  | retireNode m _ =>
    refine ⟨fun _ _ => rfl, fun n hn => ?_, fun _ _ => rfl, fun _ _ => rfl⟩
    have : m ≠ n := fun h => hn (congrArg some h)
    simp [apply, applyNodes, applyNodeKinds, this]
  | labelEdge e k a b _ ends _ _ _ _ =>
    refine ⟨fun _ _ => rfl, fun _ _ => ⟨by simp [apply, applyNodes], by simp [apply, applyNodeKinds]⟩,
      fun d hd => ?_, fun _ _ => by simp [apply, applyClaims]⟩
    have : ¬ e = d := fun h => hd (congrArg some h)
    simp [apply, applyEdges, ends, this]
  | retireEdge e listed _ =>
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    refine ⟨fun _ _ => rfl, fun _ _ => ⟨by simp [apply, applyNodes], by simp [apply, applyNodeKinds]⟩,
      fun d hd => ?_, fun _ _ => by simp [apply, applyClaims]⟩
    have : ¬ e = d := fun h => hd (congrArg some h)
    simp [apply, applyEdges, ends, this]
  | retireClaim c old lease _ =>
    have h2 := (leaseOf_some lease).2.1
    refine ⟨fun _ _ => rfl, fun _ _ => ⟨by simp [apply, applyNodes], by simp [apply, applyNodeKinds]⟩,
      fun _ _ => by simp [apply, applyEdges], fun d hd => ?_⟩
    have : c ≠ d := by rintro rfl; simp [Op.claimTargets] at hd
    simp [apply, applyClaims, lease, retiredRow, h2, this]
  | transferClaim o h x old lease _ _ _ _ =>
    have h2 := (leaseOf_some lease).2.1
    refine ⟨fun _ _ => rfl, fun _ _ => ⟨by simp [apply, applyNodes], by simp [apply, applyNodeKinds]⟩,
      fun _ _ => by simp [apply, applyEdges], fun d hd => ?_⟩
    simp only [Op.claimTargets, List.mem_cons, List.not_mem_nil, or_false, not_or] at hd
    have a := Ne.symm hd.1
    have b := Ne.symm hd.2
    simp [apply, applyClaims, lease, retiredRow, h2, a, b]
  | acquireClaim n h x _ _ _ =>
    refine ⟨fun _ _ => rfl, fun _ _ => ⟨rfl, rfl⟩, fun _ _ => rfl, fun d hd => ?_⟩
    have : s.lastId + 1 ≠ d := by rintro rfl; simp [Op.claimTargets] at hd
    simp [apply, applyClaims, this]
  | createEdge _ _ _ _ _ _ _ =>
    refine ⟨fun _ _ => rfl, fun _ _ => ⟨rfl, rfl⟩, fun _ h => ?_, fun _ _ => rfl⟩
    simp only [Op.edgeTarget, ne_eq, Option.some.injEq] at h
    simp [apply, applyEdges, h]
  | addKind k _ _ =>
    refine ⟨fun j hj => ?_, fun _ _ => ⟨rfl, rfl⟩, fun _ _ => rfl, fun _ _ => rfl⟩
    simp only [Op.kindTarget, ne_eq, Option.some.injEq] at hj
    simp [apply, applyKinds, hj]
  | retireKind k _ _ =>
    refine ⟨fun j hj => ?_, fun _ _ => ⟨rfl, rfl⟩, fun _ _ => rfl, fun _ _ => rfl⟩
    simp only [Op.kindTarget, ne_eq, Option.some.injEq] at hj
    simp [apply, applyKinds, hj]

inductive Life where
  | live
  | retired
  deriving DecidableEq, Repr

structure EdgeFact where
  src : NodeId
  dst : NodeId
  kind : KindName
  life : Life
  deriving DecidableEq, Repr

structure ClaimFact where
  lease : ClaimRow
  life : Life
  deriving DecidableEq, Repr

structure Facts (L : Type) where
  kind : L → Option Life
  node : NodeId → Option Life
  key : String → Option (NodeId × Life)
  nodeKind : NodeId → L → Option (Option String)
  edge : EdgeId → Option EdgeFact
  edgeTriple : NodeId → NodeId → L → Bool
  claim : ClaimId → Option ClaimFact
  latest : NodeId → Option ClaimId

def lifeOf (retired : Bool) : Life := if retired then .retired else .live

def birthKey (s : State KindName) (n : NodeId) : Option String :=
  (s.nodes.find? fun r => r.node == n && match r.action with | .create _ => true | .retire => false).bind
    fun r => r.action.key

def linkedEdgeKind (s : State KindName) (e : EdgeId) : Option KindName :=
  (s.edges.find? fun r => r.edge == e && !r.entry.isRetired).bind fun r =>
    match r.entry with
    | .linked k => some k
    | .retired => none

def edgeKindOf (s : State KindName) (e : EdgeId) : KindName :=
  match s.currentEdgeKind e with
  | some k => k
  | none => (linkedEdgeKind s e).getD ""

def facts (s : State KindName) : Facts KindName :=
  { kind := fun k => if kindKnown s.kinds k then some (lifeOf (kindRetired s.kinds k)) else none
    node := fun n => if s.nodeKnown n then some (lifeOf (s.nodeRetired n)) else none
    key := fun key =>
      (s.nodes.find? fun r => r.action == .create (some key)).map fun r =>
        ⟨r.node, lifeOf (s.nodeRetired r.node)⟩
    nodeKind := fun n k =>
      if s.nodeLive n then
        match s.latestNodeKind n k with
        | some r =>
          match r.action with
          | .set v => some v
          | .unset => none
        | none => none
      else none
    edge := fun e => (s.edges.find? fun r => r.edge == e).map fun r =>
      ⟨r.src, r.dst, edgeKindOf s e, lifeOf (s.edgeRetired e)⟩
    edgeTriple := fun a b k => s.edgeTripleActive a b k
    claim := fun c => (s.leaseOf c).map fun r => ⟨r, lifeOf (s.claimRetired c)⟩
    latest := fun n =>
      (s.claims.find? fun r => r.node == n && r.status == .leased).map ClaimRow.claim }

def setAt {K V : Type} [DecidableEq K] (m : K → Option V) (k : K) (v : V) : K → Option V :=
  fun j => if j = k then some v else m j

def emptyFacts : Facts KindName :=
  ⟨fun _ => none, fun _ => none, fun _ => none, fun _ _ => none, fun _ => none, fun _ _ _ => false,
    fun _ => none, fun _ => none⟩

def advance (f : Facts KindName) (id : EventId) : Op KindName → Facts KindName
  | .addKind k => { f with kind := setAt f.kind k .live }
  | .retireKind k => { f with kind := setAt f.kind k .retired }
  | .createNode key k v =>
    { f with
      node := setAt f.node id .live
      key := match key with
        | none => f.key
        | some name => setAt f.key name ⟨id, .live⟩
      nodeKind := fun n j => if n = id then (if j = k then some v else none) else f.nodeKind n j }
  | .setNodeKind n k v =>
    { f with nodeKind := fun m j => if m = n && j = k then some v else f.nodeKind m j }
  | .unsetNodeKind n k =>
    { f with nodeKind := fun m j => if m = n && j = k then none else f.nodeKind m j }
  | .retireNode n =>
    { f with
      node := setAt f.node n .retired
      key := fun name =>
        match f.key name with
        | some (m, life) => if m = n then some (m, .retired) else some (m, life)
        | none => none
      nodeKind := fun m k => if m = n then none else f.nodeKind m k }
  | .createEdge a b k =>
    { f with
      edge := setAt f.edge id ⟨a, b, k, .live⟩
      edgeTriple := fun x y j => if x = a && y = b && j = k then true else f.edgeTriple x y j }
  | .labelEdge e k =>
    match f.edge e with
    | none => f
    | some old =>
      { f with
        edge := setAt f.edge e ⟨old.src, old.dst, k, .live⟩
        edgeTriple := fun x y j =>
          if x = old.src && y = old.dst && j = k then true
          else if x = old.src && y = old.dst && j = old.kind then false
          else f.edgeTriple x y j }
  | .retireEdge e =>
    match f.edge e with
    | none => f
    | some old =>
      { f with
        edge := setAt f.edge e ⟨old.src, old.dst, old.kind, .retired⟩
        edgeTriple := fun x y j =>
          if x = old.src && y = old.dst && j = old.kind then false
          else f.edgeTriple x y j }
  | .acquireClaim n h x =>
    { f with
      claim := setAt f.claim id ⟨⟨id, id, n, h, .leased, x⟩, .live⟩
      latest := setAt f.latest n id }
  | .retireClaim c =>
    match f.claim c with
    | none => f
    | some old => { f with claim := setAt f.claim c ⟨old.lease, .retired⟩ }
  | .transferClaim o h x =>
    match f.claim o with
    | none => f
    | some old =>
      { f with
        claim := setAt (setAt f.claim o ⟨old.lease, .retired⟩) id
          ⟨⟨id, id, old.lease.node, h, .leased, x⟩, .live⟩
        latest := setAt f.latest old.lease.node id }

def heldFact (f : Facts KindName) (n : NodeId) (ts : Timestamp) : Bool :=
  match f.latest n with
  | none => false
  | some c =>
    match f.claim c with
    | none => false
    | some r => r.life == .live && decide (ts < r.lease.expiresAt)

def factKindRules (f : Facts KindName) : Op KindName → Rules
  | .addKind k =>
    [(.emptyKind, !validKind k), (.kindWasRetired, f.kind k == some .retired), (.kindExists, (f.kind k).isSome)]
  | .retireKind k =>
    [(.emptyKind, !validKind k), (.kindUnknown, (f.kind k).isNone), (.kindAlreadyRetired, f.kind k == some .retired)]
  | .createNode _ k _ => [(.kindInactive, f.kind k != some .live)]
  | .setNodeKind _ k _ => [(.kindInactive, f.kind k != some .live)]
  | .createEdge _ _ k => [(.kindInactive, f.kind k != some .live)]
  | .labelEdge _ k => [(.kindInactive, f.kind k != some .live)]
  | _ => []

def factKeyRules (f : Facts KindName) : Op KindName → Rules
  | .createNode key _ _ =>
    [(.emptyKey, emptyKey key),
     (.keyWasRetired, match key with
        | some k => match f.key k with | some p => p.2 == .retired | none => false
        | none => false),
     (.keyExists, match key with | some k => (f.key k).isSome | none => false)]
  | _ => []

def edgeRetiredFact (f : Facts KindName) (e : EdgeId) : Bool :=
  match f.edge e with | some r => r.life == .retired | none => false

def storedEndpointFact (f : Facts KindName) (e : EdgeId) : Bool :=
  match f.edge e with
  | none => false
  | some r => f.node r.src == some .retired || f.node r.dst == some .retired

def factGraphRules (f : Facts KindName) (ts : Timestamp) : Op KindName → Rules
  | .addKind _ => []
  | .retireKind _ => []
  | .createNode _ _ _ => []
  | .setNodeKind n _ _ =>
    [(.nodeUnknown, (f.node n).isNone), (.nodeRetired, f.node n == some .retired)]
  | .unsetNodeKind n k =>
    [(.nodeUnknown, (f.node n).isNone), (.nodeRetired, f.node n == some .retired),
     (.nodeKindNotPresent, (f.nodeKind n k).isNone)]
  | .retireNode n =>
    [(.nodeUnknown, (f.node n).isNone), (.nodeRetired, f.node n == some .retired)]
  | .createEdge a b k =>
    [(.endpointUnknown, (f.node a).isNone || (f.node b).isNone),
     (.endpointRetired, f.node a == some .retired || f.node b == some .retired),
     (.edgeExists, f.edgeTriple a b k)]
  | .labelEdge e k =>
    [(.edgeUnknown, (f.edge e).isNone),
     (.edgeRetired, edgeRetiredFact f e),
     (.endpointRetired, storedEndpointFact f e),
     (.edgeExists, match f.edge e with | none => false | some r => f.edgeTriple r.src r.dst k)]
  | .retireEdge e => [(.edgeUnknown, (f.edge e).isNone), (.edgeRetired, edgeRetiredFact f e)]
  | .acquireClaim n _ x =>
    [(.claimNodeUnknown, (f.node n).isNone),
     (.claimNodeRetired, f.node n == some .retired),
     (.expiryNotFuture, decide (x ≤ ts)),
     (.nodeHeld, heldFact f n ts)]
  | .retireClaim c =>
    match f.claim c with
    | none => [(.claimUnknown, true)]
    | some old => [(.claimAlreadyRetired, old.life == .retired)]
  | .transferClaim o _ x =>
    match f.claim o with
    | none => [(.claimUnknown, true)]
    | some old =>
      [(.claimAlreadyRetired, old.life == .retired),
       (.transferNodeRetired, f.node old.lease.node == some .retired),
       (.claimExpired, decide (old.lease.expiresAt ≤ ts)),
       (.expiryNotFuture, decide (x ≤ ts))]

def factCheck (s : State KindName) (f : Facts KindName) (ts : Timestamp) (op : Op KindName) :
    Option Reject :=
  firstBroken (limitRules s ts op ++ factKeyRules f op ++ factKindRules f op ++ factGraphRules f ts op)

theorem nodeKnown_of_retired (s : State KindName) (n : NodeId) (h : s.nodeRetired n = true) :
    s.nodeKnown n = true := by
  obtain ⟨r, hr, hn, _⟩ := (nodeRetired_iff s n).mp h
  exact (nodeKnown_iff s n).mpr ⟨r, hr, hn⟩

theorem kindKnown_of_retired (ks : List (KindRow KindName)) (k : KindName)
    (h : kindRetired ks k = true) : kindKnown ks k = true :=
  (kindKnown_iff ks k).mpr (listed_of_kindIs ((kindRetired_iff ks k).mp h))

theorem factKindRules_eq (s : State KindName) (op : Op KindName) :
    factKindRules (facts s) op = kindRules s.kinds op := by
  have key : ∀ k, ((facts s).kind k == some .retired) = kindRetired s.kinds k ∧
      ((facts s).kind k).isSome = kindKnown s.kinds k ∧
      ((facts s).kind k).isNone = !kindKnown s.kinds k ∧
      ((facts s).kind k != some .live) = (!kindKnown s.kinds k || kindRetired s.kinds k) := by
    intro k
    have := kindKnown_of_retired s.kinds k
    cases h1 : kindKnown s.kinds k <;> cases h2 : kindRetired s.kinds k <;>
      simp_all [facts, lifeOf]
  have live : ∀ k, (!kindActive s.kinds k) = ((facts s).kind k != some .live) := by
    intro k
    have := key k
    simp [kindActive, this.2.2.2]
  cases op <;> simp only [factKindRules, kindRules, key, live]

theorem keyFact_eq (s : State KindName) (h : Inv s) (name : String) :
    ((facts s).key name).isSome = keyKnown s.nodes name ∧
      (match (facts s).key name with | some p => p.2 == .retired | none => false) = keyRetired s.nodes name := by
  cases hf : s.nodes.find? (fun r => r.action == .create (some name)) with
  | none =>
    have hk : keyKnown s.nodes name = false := by
      simp only [keyKnown, List.any_eq_false]
      exact List.find?_eq_none.mp hf
    have hr : keyRetired s.nodes name = false := by
      simp only [keyRetired, List.any_eq_false]
      intro r hr
      have := List.find?_eq_none.mp hf r hr
      simp at this
      simp [this]
    simp [facts, hf, hk, hr]
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have hp := List.find?_some hf
    have hk : keyKnown s.nodes name = true := List.any_eq_true.mpr ⟨r, hr, hp⟩
    have hkey : r.action = .create (some name) := by simpa using hp
    have same_key (q : NodeRow) (hq : q ∈ s.nodes) (ha : q.action = .create (some name)) :
        q.node = r.node := by
      rcases pairwise_split h.uniqueKey hq hr with e | pw | pw
      · subst e; rfl
      · exact absurd hkey (pw name ha)
      · exact absurd ha (pw name hkey)
    cases hg : s.nodeRetired r.node
    · have hret : keyRetired s.nodes name = false := by
        simp only [keyRetired, List.any_eq_false]
        intro q hq
        intro hbad
        simp only [Bool.and_eq_true, beq_iff_eq] at hbad
        have hn := same_key q hq hbad.1
        have : s.nodeRetired q.node = true := hbad.2
        have : s.nodeRetired r.node = true := by simpa [hn] using this
        simp [hg] at this
      simp [facts, hf, hk, hret, hg, lifeOf]
    · have hret : keyRetired s.nodes name = true := by
        simp only [keyRetired, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
        refine ⟨r, hr, hkey, ?_⟩
        simpa [State.nodeRetired] using hg
      simp [facts, hf, hk, hret, hg, lifeOf]

theorem heldFact_eq (s : State KindName) (h : Inv s) (n : NodeId) (ts : Timestamp)
    (now : s.lastTime ≤ ts) : heldFact (facts s) n ts = s.nodeHeld n ts := by
  rw [Bool.eq_iff_iff]
  constructor
  · intro hh
    unfold heldFact at hh
    cases hl : s.claims.find? (fun r => r.node == n && r.status == .leased) with
    | none => simp [facts, hl] at hh
    | some r =>
      have hr := List.mem_of_find?_eq_some hl
      have hp := List.find?_some hl
      simp only [Bool.and_eq_true, beq_iff_eq] at hp
      cases hc : s.leaseOf r.claim with
      | none => simp [facts, hl, hc] at hh
      | some q =>
        have hq := leaseOf_some hc
        have : r = q := lease_row_unique s h r q hr hq.1 hq.2.1.symm hp.2 hq.2.2
        subst this
        simp only [facts, hl, hc, Option.map_some, Bool.and_eq_true, beq_iff_eq,
          decide_eq_true_eq] at hh
        simp only [State.nodeHeld, List.any_eq_true, Bool.and_eq_true, beq_iff_eq,
          Bool.not_eq_true', decide_eq_true_eq]
        refine ⟨r, hr, ⟨⟨hp.1, hp.2⟩, ?_⟩, hh.2⟩
        cases hx : s.claimRetired r.claim with
        | false => rfl
        | true => simp [hx, lifeOf] at hh
  · intro hh
    simp only [State.nodeHeld, List.any_eq_true, Bool.and_eq_true, beq_iff_eq,
      Bool.not_eq_true', decide_eq_true_eq] at hh
    obtain ⟨q, hq, ⟨⟨hn, hs⟩, hg⟩, ht⟩ := hh
    cases hl : s.claims.find? (fun r => r.node == n && r.status == .leased) with
    | none =>
      have := List.find?_eq_none.mp hl q hq
      simp [hn, hs] at this
    | some r =>
      have hr := List.mem_of_find?_eq_some hl
      have hp := List.find?_some hl
      simp only [Bool.and_eq_true, beq_iff_eq] at hp
      have eqn : r = q := by
        obtain ⟨_, as, bs, hsplit, hbefore⟩ := List.find?_eq_some_iff_append.mp hl
        rw [hsplit] at hq
        rcases List.mem_append.mp hq with ha | hb
        · have := hbefore q ha
          simp [hn, hs] at this
        · rcases List.mem_cons.mp hb with e | hb
          · exact e.symm
          · have pw := h.oneLease
            rw [hsplit] at pw
            have := (List.pairwise_cons.mp (List.pairwise_append.mp pw).2.1).1 q hb hp.2 hs
              (hp.1.trans hn.symm)
            rcases this with g | g
            · exact absurd ((claimRetired_iff _ _).mpr g) (by simp [hg])
            · exact absurd ht (Int.not_lt.mpr (Int.le_trans g now))
      subst eqn
      have hc : s.leaseOf r.claim = some r := by
        cases hc : s.leaseOf r.claim with
        | none =>
          have := List.find?_eq_none.mp hc r hr
          simp [hs] at this
        | some q =>
          have hq := leaseOf_some hc
          rw [lease_row_unique s h r q hr hq.1 hq.2.1.symm hs hq.2.2]
      simp [heldFact, facts, hl, hc, hg, lifeOf, ht]

theorem nodeKindFact_eq (s : State KindName) (n : NodeId) (k : KindName) :
    ((facts s).nodeKind n k).isNone = !s.nodeHasKind n k := by
  cases hlive : s.nodeLive n
  · simp [facts, State.nodeHasKind, hlive]
  · simp [facts, State.nodeHasKind, hlive]
    cases hl : s.latestNodeKind n k with
    | none => simp [hl]
    | some row =>
      cases ha : row.action <;> simp [hl, ha, NodeKindAction.isSet]

theorem edgeFact_endpoints (s : State KindName) (e : EdgeId) :
    ((facts s).edge e).map (fun r => (r.src, r.dst)) = s.edgeEndpoints e := by
  simp only [facts, State.edgeEndpoints, Option.map_map, Function.comp_def]

theorem edgeFact_life (s : State KindName) (e : EdgeId) :
    edgeRetiredFact (facts s) e = s.edgeRetired e ∧ ((facts s).edge e).isNone = !s.edgeKnown e := by
  cases hf : s.edges.find? (fun r => r.edge == e) with
  | none =>
    have := List.find?_eq_none.mp hf
    have hk : s.edgeKnown e = false := by
      simp only [State.edgeKnown, List.any_eq_false]; exact this
    have hg : s.edgeRetired e = false := by
      simp only [State.edgeRetired, List.any_eq_false]
      intro r hr; simp [this r hr]
    simp [edgeRetiredFact, facts, hf, hk, hg]
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have he := List.find?_some hf
    have hk : s.edgeKnown e = true := List.any_eq_true.mpr ⟨r, hr, he⟩
    cases hg : s.edgeRetired e <;> simp [edgeRetiredFact, facts, hf, hk, hg, lifeOf]

theorem factKeyRules_eq (s : State KindName) (h : Inv s) (op : Op KindName) :
    factKeyRules (facts s) op = keyRules s.nodes op := by
  cases op with
  | createNode key k v =>
    cases key with
    | none => simp [factKeyRules, keyRules]
    | some name =>
      have := keyFact_eq s h name
      simp [factKeyRules, keyRules, this.1, this.2]
  | _ => simp [factKeyRules, keyRules]

theorem factGraphRules_eq (s : State KindName) (h : Inv s) (ts : Timestamp) (now : s.lastTime ≤ ts)
    (op : Op KindName) : factGraphRules (facts s) ts op = graphRules s ts op := by
  have node : ∀ n, ((facts s).node n == some .retired) = s.nodeRetired n ∧
      ((facts s).node n).isNone = !s.nodeKnown n := by
    intro n
    have := nodeKnown_of_retired s n
    cases h1 : s.nodeKnown n <;> cases h2 : s.nodeRetired n <;>
      simp_all [facts, lifeOf]
  have life : ∀ b, (lifeOf b == Life.retired) = b := by intro b; cases b <;> rfl
  have stored : ∀ e, storedEndpointFact (facts s) e = s.storedEndpointRetired e := by
    intro e
    simp only [storedEndpointFact, State.storedEndpointRetired, ← edgeFact_endpoints]
    cases (facts s).edge e with
    | none => rfl
    | some r => simp only [Option.map_some, node]
  have nk : ∀ n k, ((facts s).nodeKind n k).isNone = !s.nodeHasKind n k := nodeKindFact_eq s
  cases op with
  | retireClaim c =>
    cases hl : s.leaseOf c <;> simp [factGraphRules, graphRules, facts, hl, life]
  | transferClaim o h' x =>
    cases hl : s.leaseOf o with
    | none => simp [factGraphRules, graphRules, facts, hl]
    | some old =>
      have : (facts s).claim o = some ⟨old, lifeOf (s.claimRetired o)⟩ := by simp [facts, hl]
      simp only [factGraphRules, graphRules, this, hl, life, node]
  | unsetNodeKind n k =>
    simp only [factGraphRules, graphRules, node, nk]
  | createEdge a b k =>
    have na := node a
    have nb := node b
    simp [factGraphRules, graphRules]
    cases hka : s.nodeKnown a <;> cases hra : s.nodeRetired a <;>
      cases hkb : s.nodeKnown b <;> cases hrb : s.nodeRetired b <;>
      simp_all [facts, lifeOf]
  | labelEdge e k =>
    simp only [factGraphRules, graphRules, stored, (edgeFact_life s e).1, (edgeFact_life s e).2]
    cases he : s.edgeEndpoints e with
    | none =>
      have hk : s.edgeKnown e = false := by
        cases hk : s.edgeKnown e
        · rfl
        · obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed ((edgeKnown_iff s e).mp hk)
          simp [he] at ends
      have hf : (facts s).edge e = none := by
        cases hfe : (facts s).edge e
        · rfl
        · have := (edgeFact_life s e).2
          simp [hfe, hk] at this
      simp [he, hf, hk]
    | some p =>
      have hf : (facts s).edge e = some ⟨p.1, p.2, edgeKindOf s e, lifeOf (s.edgeRetired e)⟩ := by
        simp only [State.edgeEndpoints, Option.map_eq_some_iff, Prod.mk.injEq] at he
        obtain ⟨r, h1, rfl, rfl⟩ := he
        simp [facts, h1]
      cases hfind : s.edges.find? (fun r => r.edge == e) with
      | none =>
        simp [facts, hfind] at hf
      | some r =>
        have hr : r.src = p.1 ∧ r.dst = p.2 := by
          simp [State.edgeEndpoints, hfind] at he
          exact ⟨congrArg Prod.fst he, congrArg Prod.snd he⟩
        simp [facts, hfind, hr]
  | _ =>
    simp only [factGraphRules, graphRules, node, stored, (edgeFact_life s _).1,
      (edgeFact_life s _).2, heldFact_eq s h _ ts now]

theorem factCheck_eq_check (s : State KindName) (h : Inv s) (ts : Timestamp) (op : Op KindName) :
    factCheck s (facts s) ts op = check s ts op := by
  by_cases now : s.lastTime ≤ ts
  · simp only [factCheck, check, rules, factKindRules_eq, factKeyRules_eq s h, factGraphRules_eq s h ts now]
  · have hc : decide (ts < s.lastTime) = true := by simpa using now
    simp only [factCheck, check, rules, limitRules, hc, List.cons_append, firstBroken]
    repeat' split
    all_goals simp_all

theorem facts_genesis (t0 : Timestamp) : facts (genesis t0 : State KindName) = emptyFacts := by
  simp [facts, genesis, emptyFacts, kindKnown, State.nodeKnown, State.leaseOf, State.nodeLive,
    State.nodeRetired, State.latestNodeKind, State.edgeTripleActive, State.edgeKnown]

def stepFacts (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    Except Reject (State KindName) :=
  match factCheck s (facts s) ts op with
  | some r => .error r
  | none => .ok (apply s ts op)

theorem stepFacts_eq_step (s : State KindName) (h : Inv s) (ts : Timestamp) (op : Op KindName) :
    stepFacts s ts op = step s ts op := by
  unfold stepFacts step
  rw [factCheck_eq_check s h]
  rfl

theorem fresh_nodeKind (s : State KindName) (inv : Inv s) (room : s.lastId.toNat < maxEventId)
    (r : NodeKindRow KindName) (hr : r ∈ s.nodeKinds) : r.node ≠ s.lastId + 1 := by
  intro eq
  exact (next_id_fresh s inv room).1 (eq ▸ inv.nodeKindNodes r hr)

theorem currentEdgeKind_same_edges (s t : State KindName) (he : t.edges = s.edges) :
    t.currentEdgeKind = s.currentEdgeKind ∧ t.edgeRetired = s.edgeRetired ∧
      t.edgeTripleActive = s.edgeTripleActive := by
  have hr : t.edgeRetired = s.edgeRetired := by funext e; simp [State.edgeRetired, he]
  have ck : t.currentEdgeKind = s.currentEdgeKind := by
    funext e; simp [State.currentEdgeKind, he, hr]
  refine ⟨ck, hr, ?_⟩
  funext a b k
  simp [State.edgeTripleActive, he, ck]

theorem linkedEdgeKind_same_edges (s t : State KindName) (he : t.edges = s.edges) :
    linkedEdgeKind t = linkedEdgeKind s := by
  funext e
  simp [linkedEdgeKind, he]

theorem edgeKindOf_same_edges (s t : State KindName) (he : t.edges = s.edges) :
    edgeKindOf t = edgeKindOf s := by
  have ck := (currentEdgeKind_same_edges s t he).1
  have lk := linkedEdgeKind_same_edges s t he
  funext e
  simp [edgeKindOf, ck, lk]

theorem nodeFacts_same (s t : State KindName) (hn : t.nodes = s.nodes)
    (hk : t.nodeKinds = s.nodeKinds) :
    (facts t).node = (facts s).node ∧ (facts t).key = (facts s).key ∧
      (facts t).nodeKind = (facts s).nodeKind := by
  have live : ∀ n, t.nodeLive n = s.nodeLive n := by
    intro n; simp [State.nodeLive, State.nodeKnown, State.nodeRetired, hn]
  have latest : ∀ n k, t.latestNodeKind n k = s.latestNodeKind n k := by
    intro n k; simp [State.latestNodeKind, hk]
  refine ⟨?_, ?_, ?_⟩
  · funext n; simp [facts, State.nodeKnown, State.nodeRetired, hn]
  · funext key; simp [facts, hn, State.nodeRetired]
  · funext n k; simp [facts, live, latest]

theorem edgeFacts_same (s t : State KindName) (he : t.edges = s.edges) :
    (facts t).edge = (facts s).edge ∧ (facts t).edgeTriple = (facts s).edgeTriple := by
  have ck := currentEdgeKind_same_edges s t he
  have ek := edgeKindOf_same_edges s t he
  refine ⟨?_, ?_⟩
  · funext e; simp [facts, he, ck.2.1, ek]
  · funext a b k; simp [facts, ck.2.2]

theorem claimFacts_same (s t : State KindName) (hc : t.claims = s.claims) :
    (facts t).claim = (facts s).claim ∧ (facts t).latest = (facts s).latest := by
  have retired : ∀ c, t.claimRetired c = s.claimRetired c := by
    intro c; simp [State.claimRetired, hc]
  have lease : ∀ c, t.leaseOf c = s.leaseOf c := by
    intro c; simp [State.leaseOf, hc]
  refine ⟨?_, ?_⟩
  · funext c; simp [facts, lease, retired]
  · funext n; simp [facts, hc]

theorem kindFacts_same (s t : State KindName) (hk : t.kinds = s.kinds) :
    (facts t).kind = (facts s).kind := by
  funext k; simp [facts, hk]

theorem currentEdgeKind_some_of_open (s : State KindName) (e : EdgeId)
    (listed : EdgeListed s e) (open_ : s.edgeRetired e = false) :
    ∃ k, s.currentEdgeKind e = some k := by
  cases hf : s.edges.find? (fun r => r.edge == e) with
  | none =>
    obtain ⟨r, hr, he⟩ := listed
    have := List.find?_eq_none.mp hf r hr
    simp [he] at this
  | some r =>
    have hr := List.mem_of_find?_eq_some hf
    have hre : r.edge = e := by simpa using List.find?_some hf
    cases hentry : r.entry with
    | retired =>
      have : s.edgeRetired e = true := (edgeRetired_iff s e).mpr ⟨r, hr, hre, hentry⟩
      simp [this] at open_
    | linked k =>
      exact ⟨k, by simp [State.currentEdgeKind, hf, hentry, open_]⟩

theorem edgeKindOf_of_current (s : State KindName) (e : EdgeId) (k : KindName)
    (h : s.currentEdgeKind e = some k) : edgeKindOf s e = k := by
  simp [edgeKindOf, h]

theorem nodeLive_create (s : State KindName) (ts : Timestamp) (key : Option String)
    (k : KindName) (v : Option String) (inv : Inv s) (room : s.lastId.toNat < maxEventId) :
    (apply s ts (.createNode key k v)).nodeLive (s.lastId + 1) = true := by
  have fresh := (next_id_fresh s inv room).1
  have hk : (apply s ts (.createNode key k v)).nodeKnown (s.lastId + 1) = true := by
    simp [State.nodeKnown, apply, applyNodes]
  have hr : (apply s ts (.createNode key k v)).nodeRetired (s.lastId + 1) = false := by
    rw [State.nodeRetired, Bool.eq_false_iff]
    intro hret
    simp only [apply, applyNodes, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at hret
    obtain ⟨r, hr, hn, hgone⟩ := hret
    rcases List.mem_cons.mp hr with rfl | hr
    · simp [NodeAction.isRetired] at hgone
    · exact fresh ⟨r, hr, hn⟩
  simp [State.nodeLive, hk, hr]

theorem latest_create_same (s : State KindName) (ts : Timestamp) (key : Option String)
    (k : KindName) (v : Option String) :
    (apply s ts (.createNode key k v)).latestNodeKind (s.lastId + 1) k =
      some ⟨s.lastId + 1, s.lastId + 1, k, .set v⟩ := by
  simp [State.latestNodeKind, apply, applyNodeKinds]

theorem latest_create_other_kind (s : State KindName) (ts : Timestamp) (key : Option String)
    (k j : KindName) (v : Option String) (hj : j ≠ k) (inv : Inv s)
    (room : s.lastId.toNat < maxEventId) :
    (apply s ts (.createNode key k v)).latestNodeKind (s.lastId + 1) j = none := by
  simp only [State.latestNodeKind, apply, applyNodeKinds, List.find?_cons]
  have hkj : (k == j) = false := by simp [Ne.symm hj]
  simp [hkj]
  intro r hr hn
  exact (fresh_nodeKind s inv room r hr hn).elim

theorem latest_create_other_node (s : State KindName) (ts : Timestamp) (key : Option String)
    (k : KindName) (v : Option String) (n : NodeId) (j : KindName) (hn : n ≠ s.lastId + 1) :
    (apply s ts (.createNode key k v)).latestNodeKind n j = s.latestNodeKind n j := by
  simp [State.latestNodeKind, apply, applyNodeKinds, List.find?_cons, Ne.symm hn]

theorem nodeLive_other_create (s : State KindName) (ts : Timestamp) (key : Option String)
    (k : KindName) (v : Option String) (n : NodeId) (hn : n ≠ s.lastId + 1) :
    (apply s ts (.createNode key k v)).nodeLive n = s.nodeLive n := by
  have hk : (apply s ts (.createNode key k v)).nodeKnown n = s.nodeKnown n := by
    simp [State.nodeKnown, apply, applyNodes, Ne.symm hn]
  have hr : (apply s ts (.createNode key k v)).nodeRetired n = s.nodeRetired n := by
    simp [State.nodeRetired, apply, applyNodes, Ne.symm hn]
  simp [State.nodeLive, hk, hr]

theorem nodeLive_set (s : State KindName) (ts : Timestamp) (n : NodeId) (k : KindName)
    (v : Option String) : (apply s ts (.setNodeKind n k v)).nodeLive = s.nodeLive := by
  funext m; simp [State.nodeLive, State.nodeKnown, State.nodeRetired, apply, applyNodes]

theorem nodeLive_unset (s : State KindName) (ts : Timestamp) (n : NodeId) (k : KindName) :
    (apply s ts (.unsetNodeKind n k)).nodeLive = s.nodeLive := by
  funext m; simp [State.nodeLive, State.nodeKnown, State.nodeRetired, apply, applyNodes]

theorem latest_set_same (s : State KindName) (ts : Timestamp) (n : NodeId) (k : KindName)
    (v : Option String) :
    (apply s ts (.setNodeKind n k v)).latestNodeKind n k =
      some ⟨s.lastId + 1, n, k, .set v⟩ := by
  simp [State.latestNodeKind, apply, applyNodeKinds]

theorem latest_set_other (s : State KindName) (ts : Timestamp) (n m : NodeId) (k j : KindName)
    (v : Option String) (h : ¬ (m = n ∧ j = k)) :
    (apply s ts (.setNodeKind n k v)).latestNodeKind m j = s.latestNodeKind m j := by
  simp only [State.latestNodeKind, apply, applyNodeKinds, List.find?_cons]
  have : (n == m && k == j) = false := by
    by_cases hmn : m = n
    · subst hmn
      have hjk : k ≠ j := fun eq => h ⟨rfl, eq.symm⟩
      simp [hjk]
    · simp [Ne.symm hmn]
  simp [this]

theorem latest_unset_same (s : State KindName) (ts : Timestamp) (n : NodeId) (k : KindName) :
    (apply s ts (.unsetNodeKind n k)).latestNodeKind n k =
      some ⟨s.lastId + 1, n, k, .unset⟩ := by
  simp [State.latestNodeKind, apply, applyNodeKinds]

theorem latest_unset_other (s : State KindName) (ts : Timestamp) (n m : NodeId) (k j : KindName)
    (h : ¬ (m = n ∧ j = k)) :
    (apply s ts (.unsetNodeKind n k)).latestNodeKind m j = s.latestNodeKind m j := by
  simp only [State.latestNodeKind, apply, applyNodeKinds, List.find?_cons]
  have : (n == m && k == j) = false := by
    by_cases hmn : m = n
    · subst hmn
      have hjk : k ≠ j := fun eq => h ⟨rfl, eq.symm⟩
      simp [hjk]
    · simp [Ne.symm hmn]
  simp [this]

theorem nodeRetired_retire_self (s : State KindName) (ts : Timestamp) (n : NodeId) :
    (apply s ts (.retireNode n)).nodeRetired n = true := by
  simp [State.nodeRetired, apply, applyNodes, NodeAction.isRetired]

theorem nodeRetired_retire_other (s : State KindName) (ts : Timestamp) (n m : NodeId)
    (hm : m ≠ n) : (apply s ts (.retireNode n)).nodeRetired m = s.nodeRetired m := by
  simp [State.nodeRetired, apply, applyNodes, Ne.symm hm]

theorem nodeKnown_retire (s : State KindName) (ts : Timestamp) (n m : NodeId) :
    (apply s ts (.retireNode n)).nodeKnown m = (s.nodeKnown m || (m == n)) := by
  simp only [State.nodeKnown, apply, applyNodes, List.any_cons]
  by_cases h : n = m
  · subst h; simp
  · have hm : (n == m) = false := by simp [h]
    have hm' : (m == n) = false := by simp [Ne.symm h]
    simp [hm, hm']

theorem nodeLive_retire_other (s : State KindName) (ts : Timestamp) (n m : NodeId)
    (hm : m ≠ n) : (apply s ts (.retireNode n)).nodeLive m = s.nodeLive m := by
  have hk : (apply s ts (.retireNode n)).nodeKnown m = s.nodeKnown m := by
    have hkn : (apply s ts (.retireNode n)).nodeKnown m = (s.nodeKnown m || (m == n)) :=
      nodeKnown_retire s ts n m
    rw [hkn]
    simp [hm]
  simp [State.nodeLive, hk, nodeRetired_retire_other s ts n m hm]

theorem latest_retire (s : State KindName) (ts : Timestamp) (n : NodeId) :
    (apply s ts (.retireNode n)).latestNodeKind = s.latestNodeKind := by
  funext m k; simp [State.latestNodeKind, apply, applyNodeKinds]

theorem facts_step (s s' : State KindName) (inv : Inv s) (ts : Timestamp) (op : Op KindName)
    (hs : step s ts op = .ok s') : facts s' = advance (facts s) (s.lastId + 1) op := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  obtain ⟨freshNode, freshEdge, freshClaim⟩ := next_id_fresh s inv hv.idFree
  cases hv.rule with
  | addKind k ok fresh =>
    have nodes := nodeFacts_same s (apply s ts (.addKind k))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have edges := edgeFacts_same s (apply s ts (.addKind k)) (by simp [apply, applyEdges])
    have claims := claimFacts_same s (apply s ts (.addKind k)) (by simp [apply, applyClaims])
    have hr : kindRetired s.kinds k = false :=
      (not_iff_false (kindRetired_iff _ _)).mpr fun g => fresh (listed_of_kindIs g)
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨?_, nodes.1, nodes.2.1, nodes.2.2, edges.1, edges.2, claims.1, claims.2⟩
    funext j
    by_cases hj : j = k
    · subst hj
      have hk' : kindKnown (apply s ts (.addKind j)).kinds j = true := by
        simp [kindKnown, apply, applyKinds]
      have hr' : kindRetired (apply s ts (.addKind j)).kinds j = false := by
        simp only [kindRetired, apply, applyKinds, List.any_cons, Bool.or_eq_false_iff,
          Bool.and_eq_false_iff]
        refine ⟨Or.inr (by simp), ?_⟩
        simpa [kindRetired] using hr
      simp [facts, setAt, hk', hr', lifeOf]
    · have hb : (k == j) = false := by simp [Ne.symm hj]
      have hk' : kindKnown (apply s ts (.addKind k)).kinds j = kindKnown s.kinds j := by
        simp [kindKnown, apply, applyKinds, hb]
      have hr' : kindRetired (apply s ts (.addKind k)).kinds j = kindRetired s.kinds j := by
        simp [kindRetired, apply, applyKinds, hb]
      simp [facts, setAt, hj, hk', hr']
  | retireKind k ok active =>
    have nodes := nodeFacts_same s (apply s ts (.retireKind k))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have edges := edgeFacts_same s (apply s ts (.retireKind k)) (by simp [apply, applyEdges])
    have claims := claimFacts_same s (apply s ts (.retireKind k)) (by simp [apply, applyClaims])
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨?_, nodes.1, nodes.2.1, nodes.2.2, edges.1, edges.2, claims.1, claims.2⟩
    funext j
    by_cases hj : j = k
    · subst hj
      have hk' : kindKnown (apply s ts (.retireKind j)).kinds j = true := by
        have : kindKnown s.kinds j = true := (kindKnown_iff s.kinds j).mpr active.1
        simp [kindKnown, apply, applyKinds, this]
      have hr' : kindRetired (apply s ts (.retireKind j)).kinds j = true := by
        simp [kindRetired, apply, applyKinds]
      simp [facts, setAt, hk', hr', lifeOf]
    · have hb : (k == j) = false := by simp [Ne.symm hj]
      have hk' : kindKnown (apply s ts (.retireKind k)).kinds j = kindKnown s.kinds j := by
        simp [kindKnown, apply, applyKinds, hb]
      have hr' : kindRetired (apply s ts (.retireKind k)).kinds j = kindRetired s.kinds j := by
        simp [kindRetired, apply, applyKinds, hb]
      simp [facts, setAt, hj, hk', hr']
  | createNode key k v keyOk keyFresh active =>
    have kinds := kindFacts_same s (apply s ts (.createNode key k v)) (by simp [apply, applyKinds])
    have edges := edgeFacts_same s (apply s ts (.createNode key k v)) (by simp [apply, applyEdges])
    have claims := claimFacts_same s (apply s ts (.createNode key k v)) (by simp [apply, applyClaims])
    have liveNew := nodeLive_create s ts key k v inv hv.idFree
    have retNew : (apply s ts (.createNode key k v)).nodeRetired (s.lastId + 1) = false := by
      have := liveNew
      have hk : (apply s ts (.createNode key k v)).nodeKnown (s.lastId + 1) = true := by
        simp [State.nodeKnown, apply, applyNodes]
      simp [State.nodeLive, hk] at this
      exact this
    have retOld (m : NodeId) :
        (apply s ts (.createNode key k v)).nodeRetired m = s.nodeRetired m := by
      simp [State.nodeRetired, apply, applyNodes, NodeAction.isRetired]
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨kinds, ?_, ?_, ?_, edges.1, edges.2, claims.1, claims.2⟩
    · funext n
      by_cases hn : n = s.lastId + 1
      · subst hn
        have hk : (apply s ts (.createNode key k v)).nodeKnown (s.lastId + 1) = true := by
          simp [State.nodeKnown, apply, applyNodes]
        have hr : (apply s ts (.createNode key k v)).nodeRetired (s.lastId + 1) = false := by
          have := liveNew
          simp [State.nodeLive, hk] at this
          exact this
        simp [setAt, hk, hr, lifeOf]
      · have hk : (apply s ts (.createNode key k v)).nodeKnown n = s.nodeKnown n := by
          simp [State.nodeKnown, apply, applyNodes, Ne.symm hn]
        simp [setAt, hn, hk, retOld n]
    · cases key with
      | none =>
        funext name
        have hf : (apply s ts (.createNode none k v)).nodes.find?
            (fun r => r.action == .create (some name)) =
            s.nodes.find? (fun r => r.action == .create (some name)) := by
          simp [apply, applyNodes, List.find?_cons]
        cases hfind : s.nodes.find? (fun r => r.action == .create (some name)) with
        | none => simp [hf, hfind]
        | some r =>
          have hne : r.node ≠ s.lastId + 1 := fun eq => freshNode ⟨r, List.mem_of_find?_eq_some hfind, eq⟩
          simp [hf, hfind, retOld r.node]
      | some given =>
        funext name
        by_cases hn : name = given
        · subst hn
          have hfresh : s.nodes.find? (fun r => r.action == .create (some name)) = none := by
            apply List.find?_eq_none.mpr
            intro r hr hp
            have : r.action = .create (some name) := by simpa using hp
            exact keyFresh name rfl ⟨r, hr, this⟩
          have hr : (apply s ts (.createNode (some name) k v)).nodeRetired (s.lastId + 1) = false := by
            have := liveNew
            have hk : (apply s ts (.createNode (some name) k v)).nodeKnown (s.lastId + 1) = true := by
              simp [State.nodeKnown, apply, applyNodes]
            simp [State.nodeLive, hk] at this
            exact this
          have hfind' : (apply s ts (.createNode (some name) k v)).nodes.find?
              (fun r => r.action == .create (some name)) =
              some ⟨s.lastId + 1, s.lastId + 1, .create (some name)⟩ := by
            simp [apply, applyNodes]
          simp [setAt, hfind', retNew, lifeOf]
        · have hb : (given == name) = false := by simp [Ne.symm hn]
          have hact : (NodeAction.create (some given) == NodeAction.create (some name)) = false := by
            simp [Ne.symm hn]
          have hf : (apply s ts (.createNode (some given) k v)).nodes.find?
              (fun r => r.action == .create (some name)) =
              s.nodes.find? (fun r => r.action == .create (some name)) := by
            simp [apply, applyNodes, List.find?_cons, hact]
          cases hfind : s.nodes.find? (fun r => r.action == .create (some name)) with
          | none =>
            simp [hf, hfind, setAt, hn]
          | some r =>
            simp [hf, hfind, setAt, hn, retOld r.node]
    · funext n j
      by_cases hn : n = s.lastId + 1
      · subst hn
        by_cases hj : j = k
        · subst hj
          simp [liveNew, latest_create_same, setAt]
        · have hnone := latest_create_other_kind s ts key k j v hj inv hv.idFree
          simp [liveNew, hnone, hj]
      · have hlive := nodeLive_other_create s ts key k v n hn
        have hlat := latest_create_other_node s ts key k v n j hn
        simp [hn, hlive, hlat]
  | setNodeKind n k v active live =>
    have kinds := kindFacts_same s (apply s ts (.setNodeKind n k v)) (by simp [apply, applyKinds])
    have nodes : (facts (apply s ts (.setNodeKind n k v))).node = (facts s).node ∧
        (facts (apply s ts (.setNodeKind n k v))).key = (facts s).key := by
      have hn : (apply s ts (.setNodeKind n k v)).nodes = s.nodes := by simp [apply, applyNodes]
      refine ⟨?_, ?_⟩
      · funext m; simp [facts, State.nodeKnown, State.nodeRetired, hn]
      · funext key; simp [facts, hn, State.nodeRetired]
    have edges := edgeFacts_same s (apply s ts (.setNodeKind n k v)) (by simp [apply, applyEdges])
    have claims := claimFacts_same s (apply s ts (.setNodeKind n k v)) (by simp [apply, applyClaims])
    have hlive : s.nodeLive n = true := (nodeLive_iff s n).mpr live
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2, ?_, edges.1, edges.2, claims.1, claims.2⟩
    funext m j
    by_cases hp : m = n ∧ j = k
    · obtain ⟨rfl, rfl⟩ := hp
      have hl := nodeLive_set s ts m j v
      simp [hl, hlive, latest_set_same]
    · have hl := nodeLive_set s ts n k v
      have hlat := latest_set_other s ts n m k j v hp
      simp [hp, hl, hlat]
  | unsetNodeKind n k live present =>
    have kinds := kindFacts_same s (apply s ts (.unsetNodeKind n k)) (by simp [apply, applyKinds])
    have nodes : (facts (apply s ts (.unsetNodeKind n k))).node = (facts s).node ∧
        (facts (apply s ts (.unsetNodeKind n k))).key = (facts s).key := by
      have hn : (apply s ts (.unsetNodeKind n k)).nodes = s.nodes := by simp [apply, applyNodes]
      refine ⟨?_, ?_⟩
      · funext m; simp [facts, State.nodeKnown, State.nodeRetired, hn]
      · funext key; simp [facts, hn, State.nodeRetired]
    have edges := edgeFacts_same s (apply s ts (.unsetNodeKind n k)) (by simp [apply, applyEdges])
    have claims := claimFacts_same s (apply s ts (.unsetNodeKind n k)) (by simp [apply, applyClaims])
    have hlive : s.nodeLive n = true := (nodeLive_iff s n).mpr live
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2, ?_, edges.1, edges.2, claims.1, claims.2⟩
    funext m j
    by_cases hp : m = n ∧ j = k
    · obtain ⟨rfl, rfl⟩ := hp
      have hl := nodeLive_unset s ts m j
      simp [hl, hlive, latest_unset_same]
    · have hl := nodeLive_unset s ts n k
      have hlat := latest_unset_other s ts n m k j hp
      simp [hp, hl, hlat]
  | retireNode n live =>
    have kinds := kindFacts_same s (apply s ts (.retireNode n)) (by simp [apply, applyKinds])
    have edges := edgeFacts_same s (apply s ts (.retireNode n)) (by simp [apply, applyEdges])
    have claims := claimFacts_same s (apply s ts (.retireNode n)) (by simp [apply, applyClaims])
    have hlive : s.nodeLive n = true := (nodeLive_iff s n).mpr live
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨kinds, ?_, ?_, ?_, edges.1, edges.2, claims.1, claims.2⟩
    · funext m
      by_cases hm : m = n
      · subst hm
        have hk : (apply s ts (.retireNode m)).nodeKnown m = true := by
          have : s.nodeKnown m = true := (nodeLive_iff s m).mp hlive |>.1 |> (nodeKnown_iff s m).mpr
          simp [nodeKnown_retire, this]
        simp [setAt, hk, nodeRetired_retire_self, lifeOf]
      · have hk : (apply s ts (.retireNode n)).nodeKnown m = s.nodeKnown m := by
          have hkn := nodeKnown_retire s ts n m
          rw [hkn]; simp [hm]
        simp [setAt, hm, hk, nodeRetired_retire_other s ts n m hm]
    · funext name
      cases hf : s.nodes.find? (fun r => r.action == .create (some name)) with
      | none =>
        have hf' : (apply s ts (.retireNode n)).nodes.find?
            (fun r => r.action == .create (some name)) = none := by
          simp [apply, applyNodes, List.find?_cons, hf]
        simp [hf, hf']
      | some r =>
        have hr := List.mem_of_find?_eq_some hf
        have hkey : r.action = .create (some name) := by simpa using List.find?_some hf
        have hf' : (apply s ts (.retireNode n)).nodes.find?
            (fun r => r.action == .create (some name)) = some r := by
          simp [apply, applyNodes, List.find?_cons, hf]
        by_cases hm : r.node = n
        · subst hm
          simp [hf, hf', nodeRetired_retire_self, lifeOf]
        · rw [hf']
          simp [hm, nodeRetired_retire_other s ts n r.node hm]
    · funext m j
      by_cases hm : m = n
      · subst hm
        have hret := nodeRetired_retire_self s ts m
        have hnl : (apply s ts (.retireNode m)).nodeLive m = false := by
          simp [State.nodeLive, hret]
        simp [hnl]
      · have hlive' := nodeLive_retire_other s ts n m hm
        have hlat := congrFun (congrFun (latest_retire s ts n) m) j
        simp [hm, hlive', hlat]
  | createEdge a b k active src dst freshT =>
    have kinds := kindFacts_same s (apply s ts (.createEdge a b k)) (by simp [apply, applyKinds])
    have nodes := nodeFacts_same s (apply s ts (.createEdge a b k))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have claims := claimFacts_same s (apply s ts (.createEdge a b k)) (by simp [apply, applyClaims])
    have edges' : (apply s ts (.createEdge a b k)).edges =
        ⟨s.lastId + 1, s.lastId + 1, a, b, .linked k⟩ :: s.edges := by simp [apply, applyEdges]
    have freshE : ∀ r ∈ s.edges, r.edge ≠ s.lastId + 1 :=
      fun r hr eq => freshEdge ⟨r, hr, eq⟩
    have ret_old (e : EdgeId) (he : e ≠ s.lastId + 1) :
        (apply s ts (.createEdge a b k)).edgeRetired e = s.edgeRetired e := by
      apply Bool.eq_iff_iff.mpr
      constructor
      · intro hret
        simp only [State.edgeRetired, edges', List.any_cons, Bool.or_eq_true, Bool.and_eq_true,
          beq_iff_eq] at hret
        rcases hret with ⟨heq, _⟩ | h
        · exact absurd heq.symm he
        · exact h
      · intro hret
        simp only [State.edgeRetired, edges', List.any_cons, Bool.or_eq_true]
        exact .inr hret
    have ck_old (e : EdgeId) (he : e ≠ s.lastId + 1) :
        (apply s ts (.createEdge a b k)).currentEdgeKind e = s.currentEdgeKind e := by
      have hf : (apply s ts (.createEdge a b k)).edges.find? (fun r => r.edge == e) =
          s.edges.find? (fun r => r.edge == e) := by
        simp [edges', List.find?_cons, he.symm]
      simp [State.currentEdgeKind, hf, ret_old e he]
    have ret_new : (apply s ts (.createEdge a b k)).edgeRetired (s.lastId + 1) = false := by
      apply Bool.eq_false_iff.mpr
      intro hret
      simp only [State.edgeRetired, edges', List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at hret
      obtain ⟨r, hr, heq, hrt⟩ := hret
      rcases List.mem_cons.mp hr with rfl | hr
      · simp [EdgeEntry.isRetired] at hrt
      · exact freshE r hr heq
    have ck_new : (apply s ts (.createEdge a b k)).currentEdgeKind (s.lastId + 1) = some k := by
      simp [State.currentEdgeKind, edges', ret_new]
    have lk_old (e : EdgeId) (he : e ≠ s.lastId + 1) :
        linkedEdgeKind (apply s ts (.createEdge a b k)) e = linkedEdgeKind s e := by
      simp only [linkedEdgeKind, edges', List.find?_cons]
      have : ((s.lastId + 1 == e) && !(EdgeEntry.linked k).isRetired) = false := by
        simp [Ne.symm he]
      simp [this]
    simp only [facts, advance, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2.1, nodes.2.2, ?_, ?_, claims.1, claims.2⟩
    · funext e
      by_cases he : e = s.lastId + 1
      · subst he
        simp [setAt, edges', edgeKindOf, ck_new, ret_new, lifeOf]
      · have hf : (apply s ts (.createEdge a b k)).edges.find? (fun r => r.edge == e) =
            s.edges.find? (fun r => r.edge == e) := by
          have hne : (s.lastId + 1 == e) = false := by simp [Ne.symm he]
          simp [edges', List.find?_cons, hne]
        simp [setAt, he, hf, ret_old e he, edgeKindOf, ck_old e he, lk_old e he]
    · funext x y j
      apply Bool.eq_iff_iff.mpr
      constructor
      · intro ht
        simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at ht
        obtain ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk⟩ := ht
        rw [edges'] at hr
        rcases List.mem_cons.mp hr with rfl | hr
        · have : j = k := by
            have := ck_new
            simp [this] at hk
            exact hk.symm
          have hx : x = a := hs.symm
          have hy : y = b := hd.symm
          simp [hx, hy, this]
        · have hne : r.edge ≠ s.lastId + 1 := freshE r hr
          have hk' : s.currentEdgeKind r.edge = some j := by
            rwa [← ck_old r.edge hne]
          have hold : s.edgeTripleActive x y j = true := by
            simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
            exact ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk'⟩
          simp [hold]
      · intro ht
        by_cases hnew : x = a ∧ y = b ∧ j = k
        · obtain ⟨hx, hy, hj⟩ := hnew
          rw [hx, hy, hj]
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
          refine ⟨⟨s.lastId + 1, s.lastId + 1, a, b, .linked k⟩, ?_, ?_, ck_new⟩
          · simp [edges']
          · simp
        · have hold : s.edgeTripleActive x y j = true := by
            have hdec : (decide (x = a) && decide (y = b) && decide (j = k)) = false := by
              by_cases hxa : x = a
              · by_cases hyb : y = b
                · have hjk : j ≠ k := fun eq => hnew ⟨hxa, hyb, eq⟩
                  simp [hxa, hyb, hjk]
                · simp [hxa, hyb]
              · simp [hxa]
            simpa [hdec] using ht
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at hold
          obtain ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk⟩ := hold
          have hne : r.edge ≠ s.lastId + 1 := freshE r hr
          have hk' : (apply s ts (.createEdge a b k)).currentEdgeKind r.edge = some j := by
            rwa [ck_old r.edge hne]
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
          exact ⟨r, by simp [edges', hr], ⟨⟨hb, hs⟩, hd⟩, hk'⟩
  | labelEdge e k a b active ends open_ src dst freshT =>
    have kinds := kindFacts_same s (apply s ts (.labelEdge e k)) (by simp [apply, applyKinds])
    have nodes := nodeFacts_same s (apply s ts (.labelEdge e k))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have claims := claimFacts_same s (apply s ts (.labelEdge e k)) (by simp [apply, applyClaims])
    have listed : EdgeListed s e := (edgeKnown_iff s e).mp (by
      cases hk : s.edgeKnown e
      · obtain ⟨r, hr, he, _⟩ := edgeEndpoints_some ends
        have : s.edgeKnown e = true := (edgeKnown_iff s e).mpr ⟨r, hr, he⟩
        simp [hk] at this
      · rfl)
    have openB : s.edgeRetired e = false := (not_iff_false (edgeRetired_iff s e)).mpr open_
    obtain ⟨oldK, hck⟩ := currentEdgeKind_some_of_open s e listed openB
    have hkind : edgeKindOf s e = oldK := edgeKindOf_of_current s e oldK hck
    have edges' : (apply s ts (.labelEdge e k)).edges =
        ⟨s.lastId + 1, e, a, b, .linked k⟩ :: s.edges := by simp [apply, applyEdges, ends]
    have ret_same (x : EdgeId) : (apply s ts (.labelEdge e k)).edgeRetired x = s.edgeRetired x := by
      simp [State.edgeRetired, edges', EdgeEntry.isRetired]
    have ck_e : (apply s ts (.labelEdge e k)).currentEdgeKind e = some k := by
      have : (apply s ts (.labelEdge e k)).edgeRetired e = false := by
        rw [ret_same]; exact openB
      simp [State.currentEdgeKind, edges', this]
    have ck_other (x : EdgeId) (hx : x ≠ e) :
        (apply s ts (.labelEdge e k)).currentEdgeKind x = s.currentEdgeKind x := by
      have hf : (apply s ts (.labelEdge e k)).edges.find? (fun r => r.edge == x) =
          s.edges.find? (fun r => r.edge == x) := by
        have : (e == x) = false := by simp [Ne.symm hx]
        simp [edges', List.find?_cons, this]
      simp [State.currentEdgeKind, hf, ret_same]
    have hfedge : (facts s).edge e = some ⟨a, b, oldK, .live⟩ := by
      simp only [State.edgeEndpoints, Option.map_eq_some_iff, Prod.mk.injEq] at ends
      obtain ⟨r, hfind, rfl, rfl⟩ := ends
      simp [facts, hfind, hkind, openB, lifeOf]
    have hneK : oldK ≠ k := by
      intro eq
      apply freshT
      obtain ⟨p, hp, he, ha, hb⟩ := edgeEndpoints_some ends
      obtain ⟨q, hq, hqe, hqi, _⟩ := edge_id_is_event_id s inv e listed
      have endsQ := edge_ends_of_same s inv hq hp (hqe.trans he.symm)
      have ck : s.currentEdgeKind q.edge = some k := by rw [hqe, hck, eq]
      simp only [EdgeTripleActive, State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
      exact ⟨q, hq, ⟨⟨hqi.trans hqe.symm, endsQ.1.trans ha⟩, endsQ.2.trans hb⟩, ck⟩
    simp only [advance, hfedge]
    simp only [facts, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2.1, nodes.2.2, ?_, ?_, claims.1, claims.2⟩
    · funext x
      by_cases hx : x = e
      · subst hx
        simp [setAt, edges', edgeKindOf, ck_e, ret_same, openB, lifeOf]
      · have hf : (apply s ts (.labelEdge e k)).edges.find? (fun r => r.edge == x) =
            s.edges.find? (fun r => r.edge == x) := by
          have : (e == x) = false := by simp [Ne.symm hx]
          simp [edges', List.find?_cons, this]
        have lk : linkedEdgeKind (apply s ts (.labelEdge e k)) x = linkedEdgeKind s x := by
          simp only [linkedEdgeKind, edges', List.find?_cons]
          have : ((e == x) && !(EdgeEntry.linked k).isRetired) = false := by simp [Ne.symm hx]
          simp [this]
        simp [setAt, hx, hf, ret_same, edgeKindOf, ck_other x hx, lk]
    · funext x y j
      obtain ⟨p, hp, hpe, hpa, hpb⟩ := edgeEndpoints_some ends
      have birth_old (r : EdgeRow KindName) (hr : r ∈ (apply s ts (.labelEdge e k)).edges)
          (hb : r.eventId = r.edge) : r ∈ s.edges := by
        rw [edges'] at hr
        rcases List.mem_cons.mp hr with rfl | hr
        · have hid : s.lastId + 1 = e := hb
          have bound : p.edge.toNat ≤ s.lastId.toNat := (edge_id_bound s inv p hp).2
          have next := nextId_toNat s hv.idFree
          rw [hpe, ← hid, next] at bound
          omega
        · exact hr
      have ends_of (r : EdgeRow KindName) (hr : r ∈ s.edges) (heq : r.edge = e) :
          r.src = a ∧ r.dst = b := by
        have := edge_ends_of_same s inv hr hp (heq.trans hpe.symm)
        exact ⟨this.1.trans hpa, this.2.trans hpb⟩
      have live_of_kind (r : EdgeRow KindName) (hk : s.currentEdgeKind r.edge = some j) :
          s.edgeRetired r.edge = false := by
        cases hg : s.edgeRetired r.edge
        · rfl
        · have := currentEdgeKind_none_of_retired s r.edge hg
          simp [hk] at this
      apply Bool.eq_iff_iff.mpr
      constructor
      · intro ht
        simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at ht
        obtain ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk⟩ := ht
        have hr' := birth_old r hr hb
        by_cases heq : r.edge = e
        · have hk' : (apply s ts (.labelEdge e k)).currentEdgeKind e = some j := by
            simpa [heq] using hk
          have : j = k := by
            have := ck_e
            simp [hk'] at this
            exact this
          have endsR := ends_of r hr' heq
          have hx : x = a := hs.symm.trans endsR.1
          have hy : y = b := hd.symm.trans endsR.2
          simp [hx, hy, this]
        · have hk' : s.currentEdgeKind r.edge = some j := by rwa [← ck_other r.edge heq]
          have hold : s.edgeTripleActive x y j = true := by
            simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
            exact ⟨r, hr', ⟨⟨hb, hs⟩, hd⟩, hk'⟩
          by_cases hnew : x = a ∧ y = b ∧ j = k
          · obtain ⟨hx, hy, hj⟩ := hnew; simp [hx, hy, hj]
          · by_cases holdK : x = a ∧ y = b ∧ j = oldK
            · obtain ⟨hx, hy, hj⟩ := holdK
              obtain ⟨q, hq, hqe, hqi, _⟩ := edge_id_is_event_id s inv e listed
              have hqends := ends_of q hq hqe
              have hqr : s.edgeRetired q.edge = false := by rw [hqe]; exact openB
              have same := inv.uniqueActiveEdge q hq r hr' (hqi.trans hqe.symm) hb hqr
                (live_of_kind r hk') (hqends.1.trans (hx.symm.trans hs.symm))
                (hqends.2.trans (hy.symm.trans hd.symm))
                (by rw [hqe, hck, ← hj, hk']) (by rw [hqe, hck]; simp)
              exact absurd (same.symm.trans hqe) heq
            · have hdec1 : (decide (x = a) && decide (y = b) && decide (j = k)) = false := by
                by_cases hxa : x = a
                · by_cases hyb : y = b
                  · have : j ≠ k := fun eq => hnew ⟨hxa, hyb, eq⟩
                    simp [hxa, hyb, this]
                  · simp [hxa, hyb]
                · simp [hxa]
              have hdec2 : (decide (x = a) && decide (y = b) && decide (j = oldK)) = false := by
                by_cases hxa : x = a
                · by_cases hyb : y = b
                  · have : j ≠ oldK := fun eq => holdK ⟨hxa, hyb, eq⟩
                    simp [hxa, hyb, this]
                  · simp [hxa, hyb]
                · simp [hxa]
              simp [hdec1, hdec2, hold]
      · intro ht
        by_cases hnew : x = a ∧ y = b ∧ j = k
        · obtain ⟨hx, hy, hj⟩ := hnew
          obtain ⟨q, hq, hqe, hqi, _⟩ := edge_id_is_event_id s inv e listed
          have hqends := ends_of q hq hqe
          have hkq : (apply s ts (.labelEdge e k)).currentEdgeKind q.edge = some j := by
            rw [hqe, ck_e, hj]
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
          refine ⟨q, ?_, ⟨⟨hqi.trans hqe.symm, ?_⟩, ?_⟩, hkq⟩
          · simp [edges', hq]
          · exact hqends.1.trans hx.symm
          · exact hqends.2.trans hy.symm
        · by_cases holdK : x = a ∧ y = b ∧ j = oldK
          · have hdec1 : (decide (x = a) && decide (y = b) && decide (j = k)) = false := by
              simp [holdK.1, holdK.2.1, holdK.2.2, hneK]
            have hdec2 : (decide (x = a) && decide (y = b) && decide (j = oldK)) = true := by
              simp [holdK.1, holdK.2.1, holdK.2.2]
            rw [hdec1, hdec2] at ht
            cases ht
          · have hold : s.edgeTripleActive x y j = true := by
              have hdec1 : (decide (x = a) && decide (y = b) && decide (j = k)) = false := by
                by_cases hxa : x = a
                · by_cases hyb : y = b
                  · have : j ≠ k := fun eq => hnew ⟨hxa, hyb, eq⟩
                    simp [hxa, hyb, this]
                  · simp [hxa, hyb]
                · simp [hxa]
              have hdec2 : (decide (x = a) && decide (y = b) && decide (j = oldK)) = false := by
                by_cases hxa : x = a
                · by_cases hyb : y = b
                  · have : j ≠ oldK := fun eq => holdK ⟨hxa, hyb, eq⟩
                    simp [hxa, hyb, this]
                  · simp [hxa, hyb]
                · simp [hxa]
              simpa [hdec1, hdec2] using ht
            simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at hold
            obtain ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk⟩ := hold
            have hne : r.edge ≠ e := by
              intro heq
              have endsR := ends_of r hr heq
              have hjk : j = oldK := Option.some.inj (hk.symm.trans (by rw [heq, hck]))
              exact holdK ⟨hs.symm.trans endsR.1, hd.symm.trans endsR.2, hjk⟩
            have hk' : (apply s ts (.labelEdge e k)).currentEdgeKind r.edge = some j := by
              rwa [ck_other r.edge hne]
            simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
            exact ⟨r, by simp [edges', hr], ⟨⟨hb, hs⟩, hd⟩, hk'⟩
  | retireEdge e listed open_ =>
    have kinds := kindFacts_same s (apply s ts (.retireEdge e)) (by simp [apply, applyKinds])
    have nodes := nodeFacts_same s (apply s ts (.retireEdge e))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have claims := claimFacts_same s (apply s ts (.retireEdge e)) (by simp [apply, applyClaims])
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    obtain ⟨p, hp, hpe, hpa, hpb⟩ := edgeEndpoints_some ends
    have openB : s.edgeRetired e = false := (not_iff_false (edgeRetired_iff s e)).mpr open_
    obtain ⟨oldK, hck⟩ := currentEdgeKind_some_of_open s e listed openB
    have hkind : edgeKindOf s e = oldK := edgeKindOf_of_current s e oldK hck
    have edges' : (apply s ts (.retireEdge e)).edges =
        ⟨s.lastId + 1, e, a, b, .retired⟩ :: s.edges := by simp [apply, applyEdges, ends]
    have ret_e : (apply s ts (.retireEdge e)).edgeRetired e = true := by
      simp [State.edgeRetired, edges', EdgeEntry.isRetired]
    have ret_other (x : EdgeId) (hx : x ≠ e) :
        (apply s ts (.retireEdge e)).edgeRetired x = s.edgeRetired x := by
      apply Bool.eq_iff_iff.mpr
      constructor
      · intro hret
        simp only [State.edgeRetired, edges', List.any_cons, Bool.or_eq_true, Bool.and_eq_true,
          beq_iff_eq] at hret
        rcases hret with ⟨heq, _⟩ | h
        · exact absurd heq.symm hx
        · exact h
      · intro hret
        simp only [State.edgeRetired, edges', List.any_cons, Bool.or_eq_true]
        exact .inr hret
    have ck_e : (apply s ts (.retireEdge e)).currentEdgeKind e = none :=
      currentEdgeKind_none_of_retired _ _ ret_e
    have ck_other (x : EdgeId) (hx : x ≠ e) :
        (apply s ts (.retireEdge e)).currentEdgeKind x = s.currentEdgeKind x := by
      have hf : (apply s ts (.retireEdge e)).edges.find? (fun r => r.edge == x) =
          s.edges.find? (fun r => r.edge == x) := by
        have : (e == x) = false := by simp [Ne.symm hx]
        simp [edges', List.find?_cons, this]
      simp [State.currentEdgeKind, hf, ret_other x hx]
    have find_live_linked (rows : List (EdgeRow KindName)) (row : EdgeRow KindName)
        (hf : rows.find? (fun q => q.edge == e) = some row)
        (hlive : row.entry.isRetired = false) :
        rows.find? (fun q => q.edge == e && !q.entry.isRetired) = some row := by
      induction rows generalizing row with
      | nil => cases hf
      | cons u us ih =>
        simp only [List.find?_cons] at hf ⊢
        by_cases hue : u.edge = e
        · have heq : (u.edge == e) = true := by simp [hue]
          simp [heq] at hf
          cases hf
          simp [hue, hlive]
        · have h1 : (u.edge == e) = false := by simp [hue]
          have h2 : (u.edge == e && !u.entry.isRetired) = false := by simp [h1]
          simp [h1, h2] at hf ⊢
          exact ih (row := row) hf hlive
    have lk_e : linkedEdgeKind (apply s ts (.retireEdge e)) e = some oldK := by
      have lk_before : linkedEdgeKind s e = some oldK := by
        cases hf : s.edges.find? (fun r => r.edge == e) with
        | none =>
          obtain ⟨r, hr, he⟩ := listed
          have := List.find?_eq_none.mp hf r hr
          simp [he] at this
        | some r =>
          have hre : r.edge = e := by simpa using List.find?_some hf
          cases hentry : r.entry with
          | retired =>
            have : s.edgeRetired e = true :=
              (edgeRetired_iff s e).mpr ⟨r, List.mem_of_find?_eq_some hf, hre, hentry⟩
            simp [this] at openB
          | linked k0 =>
            have hk0 : k0 = oldK := by
              have h := hck
              simp [State.currentEdgeKind, hf, hentry, openB] at h
              exact h
            have hlive : r.entry.isRetired = false := by simp [hentry, EdgeEntry.isRetired]
            have hfind := find_live_linked s.edges r hf hlive
            simp [linkedEdgeKind, hfind, hentry, hk0]
      simp only [linkedEdgeKind, edges', List.find?_cons]
      have : ((e == e) && !(EdgeEntry.retired (L := KindName)).isRetired) = false := by
        simp [EdgeEntry.isRetired]
      simp [this, EdgeEntry.isRetired]
      simpa [linkedEdgeKind, EdgeEntry.isRetired] using lk_before
    have hfedge : (facts s).edge e = some ⟨a, b, oldK, .live⟩ := by
      simp only [State.edgeEndpoints, Option.map_eq_some_iff, Prod.mk.injEq] at ends
      obtain ⟨r, hfind, rfl, rfl⟩ := ends
      simp [facts, hfind, hkind, openB, lifeOf]
    have birth_old (r : EdgeRow KindName) (hr : r ∈ (apply s ts (.retireEdge e)).edges)
        (hb : r.eventId = r.edge) : r ∈ s.edges := by
      rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have hid : s.lastId + 1 = e := hb
        have bound : p.edge.toNat ≤ s.lastId.toNat := (edge_id_bound s inv p hp).2
        have next := nextId_toNat s hv.idFree
        rw [hpe, ← hid, next] at bound
        omega
      · exact hr
    have ends_of (r : EdgeRow KindName) (hr : r ∈ s.edges) (heq : r.edge = e) :
        r.src = a ∧ r.dst = b := by
      have := edge_ends_of_same s inv hr hp (heq.trans hpe.symm)
      exact ⟨this.1.trans hpa, this.2.trans hpb⟩
    simp only [advance, hfedge]
    simp only [facts, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2.1, nodes.2.2, ?_, ?_, claims.1, claims.2⟩
    · funext x
      by_cases hx : x = e
      · subst hx
        have hkof : edgeKindOf (apply s ts (.retireEdge x)) x = oldK := by
          simp [edgeKindOf, ck_e, lk_e]
        simp [setAt, edges', hkof, ret_e, lifeOf]
      · have hf : (apply s ts (.retireEdge e)).edges.find? (fun r => r.edge == x) =
            s.edges.find? (fun r => r.edge == x) := by
          have : (e == x) = false := by simp [Ne.symm hx]
          simp [edges', List.find?_cons, this]
        have lk : linkedEdgeKind (apply s ts (.retireEdge e)) x = linkedEdgeKind s x := by
          simp only [linkedEdgeKind, edges', List.find?_cons]
          have : ((e == x) && !(EdgeEntry.retired (L := KindName)).isRetired) = false := by
            simp [Ne.symm hx]
          simp [this]
        simp [setAt, hx, hf, ret_other x hx, edgeKindOf, ck_other x hx, lk]
    · funext x y j
      apply Bool.eq_iff_iff.mpr
      constructor
      · intro ht
        simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at ht
        obtain ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk⟩ := ht
        have hr' := birth_old r hr hb
        have hne : r.edge ≠ e := by
          intro heq
          have : (apply s ts (.retireEdge e)).currentEdgeKind e = some j := by
            simpa [heq] using hk
          simp [ck_e] at this
        have hk' : s.currentEdgeKind r.edge = some j := by rwa [← ck_other r.edge hne]
        have hold : s.edgeTripleActive x y j = true := by
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
          exact ⟨r, hr', ⟨⟨hb, hs⟩, hd⟩, hk'⟩
        by_cases hclr : x = a ∧ y = b ∧ j = oldK
        · obtain ⟨hx, hy, hj⟩ := hclr
          obtain ⟨q, hq, hqe, hqi, _⟩ := edge_id_is_event_id s inv e listed
          have hqends := ends_of q hq hqe
          have hliveR : s.edgeRetired r.edge = false := by
            cases hg : s.edgeRetired r.edge
            · rfl
            · have := currentEdgeKind_none_of_retired s r.edge hg
              simp [hk'] at this
          have hqr : s.edgeRetired q.edge = false := by rw [hqe]; exact openB
          have same := inv.uniqueActiveEdge q hq r hr' (hqi.trans hqe.symm) hb hqr hliveR
            (hqends.1.trans (hx.symm.trans hs.symm))
            (hqends.2.trans (hy.symm.trans hd.symm))
            (by rw [hqe, hck, ← hj, hk']) (by rw [hqe, hck]; simp)
          exact absurd (same.symm.trans hqe) hne
        · have hdec : (decide (x = a) && decide (y = b) && decide (j = oldK)) = false := by
            by_cases hxa : x = a
            · by_cases hyb : y = b
              · have : j ≠ oldK := fun eq => hclr ⟨hxa, hyb, eq⟩
                simp [hxa, hyb, this]
              · simp [hxa, hyb]
            · simp [hxa]
          simp [hdec, hold]
      · intro ht
        by_cases hclr : x = a ∧ y = b ∧ j = oldK
        · have hdec : (decide (x = a) && decide (y = b) && decide (j = oldK)) = true := by
            simp [hclr.1, hclr.2.1, hclr.2.2]
          rw [hdec] at ht
          cases ht
        · have hold : s.edgeTripleActive x y j = true := by
            have hdec : (decide (x = a) && decide (y = b) && decide (j = oldK)) = false := by
              by_cases hxa : x = a
              · by_cases hyb : y = b
                · have : j ≠ oldK := fun eq => hclr ⟨hxa, hyb, eq⟩
                  simp [hxa, hyb, this]
                · simp [hxa, hyb]
              · simp [hxa]
            simpa [hdec] using ht
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at hold
          obtain ⟨r, hr, ⟨⟨hb, hs⟩, hd⟩, hk⟩ := hold
          have hne : r.edge ≠ e := by
            intro heq
            have endsR := ends_of r hr heq
            have hjk : j = oldK := Option.some.inj (hk.symm.trans (by rw [heq, hck]))
            exact hclr ⟨hs.symm.trans endsR.1, hd.symm.trans endsR.2, hjk⟩
          have hk' : (apply s ts (.retireEdge e)).currentEdgeKind r.edge = some j := by
            rwa [ck_other r.edge hne]
          simp only [State.edgeTripleActive, List.any_eq_true, Bool.and_eq_true, beq_iff_eq]
          exact ⟨r, by simp [edges', hr], ⟨⟨hb, hs⟩, hd⟩, hk'⟩
  | acquireClaim n h' x live future free =>
    have kinds := kindFacts_same s (apply s ts (.acquireClaim n h' x)) (by simp [apply, applyKinds])
    have nodes := nodeFacts_same s (apply s ts (.acquireClaim n h' x))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have edges := edgeFacts_same s (apply s ts (.acquireClaim n h' x)) (by simp [apply, applyEdges])
    generalize hcid : s.lastId + 1 = c at freshClaim
    have hr : (s.claims.any fun r => r.claim == c && r.status == .retired) = false :=
      (not_iff_false (claimRetired_iff s c)).mpr fun ⟨r, hr, hc, _⟩ => freshClaim ⟨r, hr, hc⟩
    simp only [facts, advance, hcid, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2.1, nodes.2.2, edges.1, edges.2, ?_, ?_⟩
    · funext j
      by_cases hj : j = c
      · subst hj
        simp [apply, applyClaims, hcid, setAt, State.leaseOf, State.claimRetired, lifeOf, hr]
      · have hb : (c == j) = false := by simp [Ne.symm hj]
        simp [apply, applyClaims, hcid, setAt, State.leaseOf, State.claimRetired, hj, hb]
    · funext j
      by_cases hj : j = n
      · subst hj
        simp [apply, applyClaims, hcid, setAt]
      · have hb : (n == j) = false := by simp [Ne.symm hj]
        simp [apply, applyClaims, hcid, setAt, hj, hb]
  | retireClaim c old lease open_ =>
    have kinds := kindFacts_same s (apply s ts (.retireClaim c)) (by simp [apply, applyKinds])
    have nodes := nodeFacts_same s (apply s ts (.retireClaim c))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have edges := edgeFacts_same s (apply s ts (.retireClaim c)) (by simp [apply, applyEdges])
    have hc := (leaseOf_some lease).2.1
    have hf : (facts s).claim c = some ⟨old, lifeOf (s.claimRetired c)⟩ := by
      simp [facts, lease]
    have openB : s.claimRetired c = false := (not_iff_false (claimRetired_iff s c)).mpr open_
    have claims' : (apply s ts (.retireClaim c)).claims =
        retiredRow (s.lastId + 1) old :: s.claims := by simp [apply, applyClaims, lease]
    have lease_same (j : ClaimId) (hj : j ≠ c) :
        (apply s ts (.retireClaim c)).leaseOf j = s.leaseOf j := by
      unfold State.leaseOf
      rw [claims', List.find?_cons]
      have hpred : ((retiredRow (s.lastId + 1) old).claim == j &&
          (retiredRow (s.lastId + 1) old).status == ClaimStatus.leased) = false := by
        simp [retiredRow, hc, Ne.symm hj]
      simp [hpred]
    have lease_self : (apply s ts (.retireClaim c)).leaseOf c = some old := by
      unfold State.leaseOf
      rw [claims', List.find?_cons]
      have hpred : ((retiredRow (s.lastId + 1) old).claim == c &&
          (retiredRow (s.lastId + 1) old).status == ClaimStatus.leased) = false := by
        simp [retiredRow]
      simp [hpred]
      exact lease
    have ret_self : (apply s ts (.retireClaim c)).claimRetired c = true := by
      simp [State.claimRetired, claims', retiredRow, hc]
    have ret_other (j : ClaimId) (hj : j ≠ c) :
        (apply s ts (.retireClaim c)).claimRetired j = s.claimRetired j := by
      simp only [State.claimRetired, claims', List.any_cons, retiredRow, hc]
      have : (c == j) = false := by simp [Ne.symm hj]
      simp [this]
    simp only [advance, hf]
    simp only [facts, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2.1, nodes.2.2, edges.1, edges.2, ?_, ?_⟩
    · funext j
      by_cases hj : j = c
      · subst hj
        simp [setAt, lease_self, ret_self, lifeOf]
      · simp [setAt, hj, lease_same j hj, ret_other j hj]
    · funext j
      simp [facts, claims', retiredRow]
  | transferClaim o h' x old lease open_ node current future =>
    have kinds := kindFacts_same s (apply s ts (.transferClaim o h' x)) (by simp [apply, applyKinds])
    have nodes := nodeFacts_same s (apply s ts (.transferClaim o h' x))
      (by simp [apply, applyNodes]) (by simp [apply, applyNodeKinds])
    have edges := edgeFacts_same s (apply s ts (.transferClaim o h' x)) (by simp [apply, applyEdges])
    generalize hcid : s.lastId + 1 = c at freshClaim
    obtain ⟨hm, hc, hst⟩ := leaseOf_some lease
    have hf : (facts s).claim o = some ⟨old, lifeOf (s.claimRetired o)⟩ := by
      simp [facts, lease]
    have hne : ¬ o = c := fun eq => freshClaim ⟨old, hm, hc.trans eq⟩
    have hr : (s.claims.any fun r => r.claim == c && r.status == .retired) = false :=
      (not_iff_false (claimRetired_iff s c)).mpr fun ⟨r, hr, hcr, _⟩ => freshClaim ⟨r, hr, hcr⟩
    have openB : s.claimRetired o = false := (not_iff_false (claimRetired_iff s o)).mpr open_
    have claims' : (apply s ts (.transferClaim o h' x)).claims =
        ⟨s.lastId + 1, c, old.node, h', .leased, x⟩ :: retiredRow (s.lastId + 1) old :: s.claims := by
      simp [apply, applyClaims, lease, hcid]
    have lease_new : (apply s ts (.transferClaim o h' x)).leaseOf c =
        some ⟨s.lastId + 1, c, old.node, h', .leased, x⟩ := by
      unfold State.leaseOf
      rw [claims', List.find?_cons]
      simp
    have lease_old : (apply s ts (.transferClaim o h' x)).leaseOf o = some old := by
      unfold State.leaseOf
      rw [claims', List.find?_cons, List.find?_cons]
      have h1 : ((c == o) && true) = false := by simp [Ne.symm hne]
      have h2 : ((retiredRow (s.lastId + 1) old).claim == o &&
          (retiredRow (s.lastId + 1) old).status == ClaimStatus.leased) = false := by
        simp [retiredRow]
      simp [h1, h2]
      exact lease
    have lease_other (j : ClaimId) (hj : j ≠ c) (hjo : j ≠ o) :
        (apply s ts (.transferClaim o h' x)).leaseOf j = s.leaseOf j := by
      unfold State.leaseOf
      rw [claims', List.find?_cons, List.find?_cons]
      have h1 : ((c == j) && true) = false := by simp [Ne.symm hj]
      have h2 : ((retiredRow (s.lastId + 1) old).claim == j &&
          (retiredRow (s.lastId + 1) old).status == ClaimStatus.leased) = false := by
        simp [retiredRow, hc, Ne.symm hjo]
      simp [h1, h2]
    have ret_new : (apply s ts (.transferClaim o h' x)).claimRetired c = false := by
      unfold State.claimRetired
      rw [claims']
      simp [retiredRow, hc, hne, hr]
    have ret_old : (apply s ts (.transferClaim o h' x)).claimRetired o = true := by
      simp [State.claimRetired, claims', retiredRow, hc]
    have ret_other (j : ClaimId) (hj : j ≠ c) (hjo : j ≠ o) :
        (apply s ts (.transferClaim o h' x)).claimRetired j = s.claimRetired j := by
      simp only [State.claimRetired, claims', List.any_cons, retiredRow, hc]
      have h1 : (c == j) = false := by simp [Ne.symm hj]
      have h2 : (o == j) = false := by simp [Ne.symm hjo]
      simp [h1, h2]
    simp only [advance, hf, hcid]
    simp only [facts, Facts.mk.injEq]
    refine ⟨kinds, nodes.1, nodes.2.1, nodes.2.2, edges.1, edges.2, ?_, ?_⟩
    · funext j
      by_cases hj : j = c
      · subst hj
        simp [setAt, lease_new, ret_new, lifeOf, hcid]
      · by_cases hjo : j = o
        · subst hjo
          simp [setAt, hj, lease_old, ret_old, lifeOf]
        · simp [setAt, hj, hjo, lease_other j hj hjo, ret_other j hj hjo]
    · funext j
      by_cases hj : j = old.node
      · subst hj
        simp [facts, claims', setAt]
      · have hb : (old.node == j) = false := by simp [Ne.symm hj]
        simp [facts, claims', setAt, hj, hb, retiredRow]

end RevisedAlgebra

