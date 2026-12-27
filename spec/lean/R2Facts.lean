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
      (∀ r ∈ es, r.eventId = s.lastId + 1) ∧ (∀ r ∈ cs, r.eventId = s.lastId + 1) := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  cases hv.rule with
  | addKind k _ _ =>
    exact ⟨[_], [], [], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | retireKind k _ _ =>
    exact ⟨[_], [], [], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | createNode key k v _ _ _ =>
    exact ⟨[], [_], [_], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | setNodeKind n k v _ _ =>
    exact ⟨[], [], [_], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | unsetNodeKind n k _ _ =>
    exact ⟨[], [], [_], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | retireNode n _ =>
    exact ⟨[], [_], [], [], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | createEdge a b k _ _ _ _ =>
    exact ⟨[], [], [], [_], [], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | labelEdge e k a b _ ends _ _ _ _ =>
    exact ⟨[], [], [], [⟨s.lastId + 1, e, a, b, .linked k⟩], [], rfl, rfl, rfl, rfl,
      by simp [apply, applyEdges, ends], rfl, by simp, by simp, by simp, by simp, by simp⟩
  | retireEdge e listed _ =>
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    exact ⟨[], [], [], [⟨s.lastId + 1, e, a, b, .retired⟩], [], rfl, rfl, rfl, rfl,
      by simp [apply, applyEdges, ends], rfl, by simp, by simp, by simp, by simp, by simp⟩
  | acquireClaim n h x _ _ _ =>
    exact ⟨[], [], [], [], [_], rfl, rfl, rfl, rfl, rfl, rfl, by simp, by simp, by simp, by simp, by simp⟩
  | retireClaim c old lease _ =>
    exact ⟨[], [], [], [], [retiredRow (s.lastId + 1) old], rfl, rfl, rfl, rfl, rfl,
      by simp [apply, applyClaims, lease], by simp, by simp, by simp, by simp, by simp [retiredRow]⟩
  | transferClaim o h x old lease _ _ _ _ =>
    exact ⟨[], [], [], [], [⟨s.lastId + 1, s.lastId + 1, old.node, h, .leased, x⟩,
      retiredRow (s.lastId + 1) old], rfl, rfl, rfl, rfl, rfl,
      by simp [apply, applyClaims, lease], by simp, by simp, by simp, by simp, by simp [retiredRow]⟩

inductive Life where
  | live
  | retired
  deriving DecidableEq, Repr

structure EdgeFact where
  src : NodeId
  dst : NodeId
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
      ⟨r.src, r.dst, lifeOf (s.edgeRetired e)⟩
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
  | .createNode key _ v =>
    { f with
      node := setAt f.node id .live
      key := match key with
        | none => f.key
        | some name => setAt f.key name ⟨id, .live⟩
      nodeKind := fun n k => if n = id then some v else f.nodeKind n k }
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
      edge := setAt f.edge id ⟨a, b, .live⟩
      edgeTriple := fun x y j => if x = a && y = b && j = k then true else f.edgeTriple x y j }
  | .labelEdge e k =>
    match f.edge e with
    | none => f
    | some old =>
      { f with
        edge := setAt f.edge e ⟨old.src, old.dst, .live⟩
        edgeTriple := fun x y j =>
          if x = old.src && y = old.dst && j = k then true
          else if x = old.src && y = old.dst then
            match f.edge e with
            | some _cur => if f.edgeTriple x y j && !(j == k) then
                if some j = (f.edge e).bind (fun _ => none) then f.edgeTriple x y j else f.edgeTriple x y j
              else f.edgeTriple x y j
            | none => f.edgeTriple x y j
          else f.edgeTriple x y j }
  | .retireEdge e =>
    match f.edge e with
    | none => f
    | some old =>
      { f with
        edge := setAt f.edge e ⟨old.src, old.dst, .retired⟩
        edgeTriple := fun x y j =>
          if x = old.src && y = old.dst then
            if f.edgeTriple x y j then
              match f.edge e with
              | some _ => false
              | none => false
            else false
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
  firstBroken (limitRules s ts op ++ factKindRules f op ++ factKeyRules f op ++ factGraphRules f ts op)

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
      have hf : (facts s).edge e = some ⟨p.1, p.2, lifeOf (s.edgeRetired e)⟩ := by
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

theorem facts_step (s s' : State KindName) (_inv : Inv s) (ts : Timestamp) (op : Op KindName)
    (_hs : step s ts op = .ok s') : facts s' = facts (apply s ts op) := by
  obtain ⟨_, rfl⟩ := (step_ok_iff s s' ts op).mp _hs
  rfl

end RevisedAlgebra
