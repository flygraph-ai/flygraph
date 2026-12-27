set_option linter.unusedSimpArgs false

namespace RevisedAlgebra

abbrev EventId := UInt64
abbrev Timestamp := Int
abbrev NodeId := UInt64
abbrev EdgeId := UInt64
abbrev ClaimId := UInt64
abbrev KindName := String

inductive Op (L : Type) where
  | addKind (kind : L)
  | retireKind (kind : L)
  | createNode (key : Option String) (kind : L) (value : Option String)
  | setNodeKind (node : NodeId) (kind : L) (value : Option String)
  | unsetNodeKind (node : NodeId) (kind : L)
  | retireNode (node : NodeId)
  | createEdge (src dst : NodeId) (kind : L)
  | labelEdge (edge : EdgeId) (kind : L)
  | retireEdge (edge : EdgeId)
  | acquireClaim (node : NodeId) (holder : String) (expiresAt : Timestamp)
  | retireClaim (claim : ClaimId)
  | transferClaim (old : ClaimId) (holder : String) (expiresAt : Timestamp)
  deriving DecidableEq, Repr

inductive Reject where
  | tooLarge
  | idsExhausted
  | clockRewind
  | emptyKind
  | kindWasRetired
  | kindExists
  | kindUnknown
  | kindAlreadyRetired
  | emptyKey
  | keyWasRetired
  | keyExists
  | kindInactive
  | nodeUnknown
  | nodeRetired
  | nodeKindNotPresent
  | edgeUnknown
  | edgeRetired
  | endpointUnknown
  | endpointRetired
  | edgeExists
  | claimNodeUnknown
  | claimNodeRetired
  | expiryNotFuture
  | nodeHeld
  | claimUnknown
  | claimAlreadyRetired
  | transferNodeRetired
  | claimExpired
  deriving DecidableEq, Repr

structure Event where
  id : EventId
  time : Timestamp
  deriving DecidableEq, Repr

inductive KindAction where
  | add
  | retire
  deriving DecidableEq, Repr

structure KindRow (L : Type) where
  eventId : EventId
  kind : L
  action : KindAction
  deriving DecidableEq, Repr

inductive NodeAction where
  | create (key : Option String)
  | retire
  deriving DecidableEq, Repr

inductive NodeKindAction where
  | set (value : Option String)
  | unset
  deriving DecidableEq, Repr

inductive EdgeEntry (L : Type) where
  | linked (kind : L)
  | retired
  deriving DecidableEq, Repr

inductive ClaimStatus where
  | leased
  | retired
  deriving DecidableEq, Repr

structure NodeRow where
  eventId : EventId
  node : NodeId
  action : NodeAction
  deriving DecidableEq, Repr

structure NodeKindRow (L : Type) where
  eventId : EventId
  node : NodeId
  kind : L
  action : NodeKindAction
  deriving DecidableEq, Repr

structure EdgeRow (L : Type) where
  eventId : EventId
  edge : EdgeId
  src : NodeId
  dst : NodeId
  entry : EdgeEntry L
  deriving DecidableEq, Repr

structure ClaimRow where
  eventId : EventId
  claim : ClaimId
  node : NodeId
  holder : String
  status : ClaimStatus
  expiresAt : Timestamp
  deriving DecidableEq, Repr

structure State (L : Type) where
  events : List Event
  kinds : List (KindRow L)
  nodes : List NodeRow
  nodeKinds : List (NodeKindRow L)
  edges : List (EdgeRow L)
  claims : List ClaimRow
  deriving DecidableEq, Repr

def genesis {L : Type} (t0 : Timestamp) : State L :=
  { events := [⟨1, t0⟩], kinds := [], nodes := [], nodeKinds := [], edges := [], claims := [] }

def State.lastId {L : Type} (s : State L) : EventId :=
  match s.events with
  | e :: _ => e.id
  | [] => 0

def State.lastTime {L : Type} (s : State L) : Timestamp :=
  match s.events with
  | e :: _ => e.time
  | [] => 0

def validKind (s : String) : Bool := !s.isEmpty

def emptyKey : Option String → Bool
  | some k => k.isEmpty
  | none => false

def NodeAction.isRetired : NodeAction → Bool
  | .retire => true
  | .create _ => false

def NodeAction.key : NodeAction → Option String
  | .create k => k
  | .retire => none

def NodeKindAction.isSet : NodeKindAction → Bool
  | .set _ => true
  | .unset => false

def EdgeEntry.isRetired {L : Type} : EdgeEntry L → Bool
  | .retired => true
  | .linked _ => false

def kindKnown {L : Type} [DecidableEq L] (kinds : List (KindRow L)) (k : L) : Bool :=
  kinds.any fun r => r.kind == k

def kindRetired {L : Type} [DecidableEq L] (kinds : List (KindRow L)) (k : L) : Bool :=
  kinds.any fun r => r.kind == k && r.action == .retire

def State.nodeKnown {L : Type} (s : State L) (n : NodeId) : Bool :=
  s.nodes.any fun r => r.node == n

def State.nodeRetired {L : Type} (s : State L) (n : NodeId) : Bool :=
  s.nodes.any fun r => r.node == n && r.action.isRetired

def State.nodeLive {L : Type} (s : State L) (n : NodeId) : Bool :=
  s.nodeKnown n && !s.nodeRetired n

def keyKnown (nodes : List NodeRow) (key : String) : Bool :=
  nodes.any fun r => r.action == .create (some key)

def keyRetired (nodes : List NodeRow) (key : String) : Bool :=
  nodes.any fun r => r.action == .create (some key) &&
    nodes.any fun q => q.node == r.node && q.action.isRetired

def State.latestNodeKind {L : Type} [DecidableEq L] (s : State L) (n : NodeId) (k : L) :
    Option (NodeKindRow L) :=
  s.nodeKinds.find? fun r => r.node == n && r.kind == k

def State.nodeHasKind {L : Type} [DecidableEq L] (s : State L) (n : NodeId) (k : L) : Bool :=
  s.nodeLive n &&
    match s.latestNodeKind n k with
    | some r => r.action.isSet
    | none => false

def State.edgeKnown {L : Type} (s : State L) (e : EdgeId) : Bool :=
  s.edges.any fun r => r.edge == e

def State.edgeRetired {L : Type} (s : State L) (e : EdgeId) : Bool :=
  s.edges.any fun r => r.edge == e && r.entry.isRetired

def State.edgeEndpoints {L : Type} (s : State L) (e : EdgeId) : Option (NodeId × NodeId) :=
  (s.edges.find? fun r => r.edge == e).map fun r => (r.src, r.dst)

def State.storedEndpointRetired {L : Type} (s : State L) (e : EdgeId) : Bool :=
  match s.edgeEndpoints e with
  | none => false
  | some (a, b) => s.nodeRetired a || s.nodeRetired b

def State.currentEdgeKind {L : Type} (s : State L) (e : EdgeId) : Option L :=
  match s.edges.find? fun r => r.edge == e with
  | some r =>
    match r.entry with
    | .linked k => if s.edgeRetired e then none else some k
    | .retired => none
  | none => none

def State.edgeTripleActive {L : Type} [DecidableEq L] (s : State L) (a b : NodeId) (k : L) : Bool :=
  s.edges.any fun r =>
    r.eventId == r.edge && r.src == a && r.dst == b && s.currentEdgeKind r.edge == some k

def State.claimKnown {L : Type} (s : State L) (c : ClaimId) : Bool :=
  s.claims.any fun r => r.claim == c

def State.claimRetired {L : Type} (s : State L) (c : ClaimId) : Bool :=
  s.claims.any fun r => r.claim == c && r.status == .retired

def State.leaseOf {L : Type} (s : State L) (c : ClaimId) : Option ClaimRow :=
  s.claims.find? fun r => r.claim == c && r.status == .leased

def State.nodeHeld {L : Type} (s : State L) (n : NodeId) (ts : Timestamp) : Bool :=
  s.claims.any fun r =>
    r.node == n && r.status == .leased && !s.claimRetired r.claim && decide (ts < r.expiresAt)

def frameLimit : Nat := 16777216
def frameCountBytes : Nat := 4
def recordHeaderBytes : Nat := 20
def genesisPayloadBytes : Nat := 1
def maxPayload : Nat :=
  frameLimit - frameCountBytes - (recordHeaderBytes + genesisPayloadBytes) - recordHeaderBytes
def maxEventId : Nat := 2 ^ 63 - 1

def textSize (s : String) : Nat := 4 + s.utf8ByteSize

def valueSize : Option String → Nat
  | none => 1
  | some s => 1 + textSize s

def opSize : Op KindName → Nat
  | .addKind k => 1 + textSize k
  | .retireKind k => 1 + textSize k
  | .createNode key k v => 1 + valueSize key + textSize k + valueSize v
  | .setNodeKind _ k v => 1 + 8 + textSize k + valueSize v
  | .unsetNodeKind _ k => 1 + 8 + textSize k
  | .retireNode _ => 1 + 8
  | .createEdge _ _ k => 1 + 8 + 8 + textSize k
  | .labelEdge _ k => 1 + 8 + textSize k
  | .retireEdge _ => 1 + 8
  | .acquireClaim _ h _ => 1 + 8 + textSize h + 8
  | .retireClaim _ => 1 + 8
  | .transferClaim _ h _ => 1 + 8 + textSize h + 8

abbrev Rules := List (Reject × Bool)

def firstBroken : Rules → Option Reject
  | [] => none
  | (r, broken) :: rest => if broken then some r else firstBroken rest

def limitRules (s : State KindName) (ts : Timestamp) (op : Op KindName) : Rules :=
  [(.tooLarge, decide (maxPayload < opSize op)),
   (.idsExhausted, decide (maxEventId ≤ s.lastId.toNat)),
   (.clockRewind, decide (ts < s.lastTime))]

def kindActive {L : Type} [DecidableEq L] (kinds : List (KindRow L)) (k : L) : Bool :=
  kindKnown kinds k && !kindRetired kinds k

def kindRules (kinds : List (KindRow KindName)) : Op KindName → Rules
  | .addKind k =>
    [(.emptyKind, !validKind k), (.kindWasRetired, kindRetired kinds k), (.kindExists, kindKnown kinds k)]
  | .retireKind k =>
    [(.emptyKind, !validKind k), (.kindUnknown, !kindKnown kinds k), (.kindAlreadyRetired, kindRetired kinds k)]
  | .createNode _ k _ => [(.kindInactive, !kindActive kinds k)]
  | .setNodeKind _ k _ => [(.kindInactive, !kindActive kinds k)]
  | .createEdge _ _ k => [(.kindInactive, !kindActive kinds k)]
  | .labelEdge _ k => [(.kindInactive, !kindActive kinds k)]
  | _ => []

def keyRules (nodes : List NodeRow) : Op KindName → Rules
  | .createNode key _ _ =>
    [(.emptyKey, emptyKey key),
     (.keyWasRetired, match key with | some k => keyRetired nodes k | none => false),
     (.keyExists, match key with | some k => keyKnown nodes k | none => false)]
  | _ => []

def endpointRules {L : Type} (s : State L) (a b : NodeId) : Rules :=
  [(.endpointUnknown, !s.nodeKnown a || !s.nodeKnown b),
   (.endpointRetired, s.nodeRetired a || s.nodeRetired b)]

def graphRules (s : State KindName) (ts : Timestamp) : Op KindName → Rules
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

def rules (s : State KindName) (ts : Timestamp) (op : Op KindName) : Rules :=
  limitRules s ts op ++ keyRules s.nodes op ++ kindRules s.kinds op ++ graphRules s ts op

def check (s : State KindName) (ts : Timestamp) (op : Op KindName) : Option Reject :=
  firstBroken (rules s ts op)

def applyKinds {L : Type} (id : EventId) (kinds : List (KindRow L)) : Op L → List (KindRow L)
  | .addKind k => ⟨id, k, .add⟩ :: kinds
  | .retireKind k => ⟨id, k, .retire⟩ :: kinds
  | _ => kinds

def retiredRow (id : EventId) (old : ClaimRow) : ClaimRow :=
  { old with eventId := id, status := .retired }

def applyNodes (id : EventId) (s : State KindName) : Op KindName → List NodeRow
  | .createNode key _ _ => ⟨id, id, .create key⟩ :: s.nodes
  | .retireNode n => ⟨id, n, .retire⟩ :: s.nodes
  | _ => s.nodes

def applyNodeKinds (id : EventId) (s : State KindName) : Op KindName → List (NodeKindRow KindName)
  | .createNode _ k v => ⟨id, id, k, .set v⟩ :: s.nodeKinds
  | .setNodeKind n k v => ⟨id, n, k, .set v⟩ :: s.nodeKinds
  | .unsetNodeKind n k => ⟨id, n, k, .unset⟩ :: s.nodeKinds
  | _ => s.nodeKinds

def applyEdges (id : EventId) (s : State KindName) : Op KindName → List (EdgeRow KindName)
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

def applyClaims (id : EventId) (s : State KindName) : Op KindName → List ClaimRow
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

def apply (s : State KindName) (ts : Timestamp) (op : Op KindName) : State KindName :=
  let id := s.lastId + 1
  { events := ⟨id, ts⟩ :: s.events
    kinds := applyKinds id s.kinds op
    nodes := applyNodes id s op
    nodeKinds := applyNodeKinds id s op
    edges := applyEdges id s op
    claims := applyClaims id s op }

def step (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    Except Reject (State KindName) :=
  match check s ts op with
  | some r => .error r
  | none => .ok (apply s ts op)

inductive Reachable : State KindName → Prop where
  | genesis (t0 : Timestamp) : Reachable (genesis t0)
  | step (s s' : State KindName) (ts : Timestamp) (op : Op KindName)
      (before : Reachable s) (accepted : step s ts op = .ok s') : Reachable s'

def KindIs {L : Type} (kinds : List (KindRow L)) (k : L) (a : KindAction) : Prop :=
  ∃ r ∈ kinds, r.kind = k ∧ r.action = a

def KindListed {L : Type} (kinds : List (KindRow L)) (k : L) : Prop :=
  ∃ r ∈ kinds, r.kind = k

def KindActive {L : Type} (kinds : List (KindRow L)) (k : L) : Prop :=
  KindListed kinds k ∧ ¬ KindIs kinds k .retire

def KeyListed (nodes : List NodeRow) (key : String) : Prop :=
  ∃ r ∈ nodes, r.action = .create (some key)

def KeyGone (nodes : List NodeRow) (key : String) : Prop :=
  ∃ r ∈ nodes, r.action = .create (some key) ∧
    ∃ q ∈ nodes, q.node = r.node ∧ q.action = .retire

def NodeListed {L : Type} (s : State L) (n : NodeId) : Prop :=
  ∃ r ∈ s.nodes, r.node = n

def NodeGone {L : Type} (s : State L) (n : NodeId) : Prop :=
  ∃ r ∈ s.nodes, r.node = n ∧ r.action = .retire

def NodeLive {L : Type} (s : State L) (n : NodeId) : Prop :=
  NodeListed s n ∧ ¬ NodeGone s n

def NodeKindPresent {L : Type} [DecidableEq L] (s : State L) (n : NodeId) (k : L) : Prop :=
  s.nodeHasKind n k = true

def EdgeListed {L : Type} (s : State L) (e : EdgeId) : Prop :=
  ∃ r ∈ s.edges, r.edge = e

def EdgeGone {L : Type} (s : State L) (e : EdgeId) : Prop :=
  ∃ r ∈ s.edges, r.edge = e ∧ r.entry = .retired

def EdgeTripleActive {L : Type} [DecidableEq L] (s : State L) (a b : NodeId) (k : L) : Prop :=
  s.edgeTripleActive a b k = true

def ClaimListed {L : Type} (s : State L) (c : ClaimId) : Prop :=
  ∃ r ∈ s.claims, r.claim = c

def ClaimGone {L : Type} (s : State L) (c : ClaimId) : Prop :=
  ∃ r ∈ s.claims, r.claim = c ∧ r.status = .retired

def LiveLease {L : Type} (s : State L) (ts : Timestamp) (r : ClaimRow) : Prop :=
  r ∈ s.claims ∧ r.status = .leased ∧ ¬ ClaimGone s r.claim ∧ ts < r.expiresAt

inductive ValidRule (s : State KindName) (ts : Timestamp) : Op KindName → Prop where
  | addKind (k) (ok : validKind k = true) (fresh : ¬ KindListed s.kinds k) :
      ValidRule s ts (.addKind k)
  | retireKind (k) (ok : validKind k = true) (active : KindActive s.kinds k) :
      ValidRule s ts (.retireKind k)
  | createNode (key k v) (keyOk : emptyKey key = false)
      (keyFresh : ∀ name, key = some name → ¬ KeyListed s.nodes name)
      (active : KindActive s.kinds k) : ValidRule s ts (.createNode key k v)
  | setNodeKind (n k v) (active : KindActive s.kinds k) (live : NodeLive s n) :
      ValidRule s ts (.setNodeKind n k v)
  | unsetNodeKind (n k) (live : NodeLive s n) (present : NodeKindPresent s n k) :
      ValidRule s ts (.unsetNodeKind n k)
  | retireNode (n) (live : NodeLive s n) : ValidRule s ts (.retireNode n)
  | createEdge (a b k) (active : KindActive s.kinds k) (src : NodeLive s a)
      (dst : NodeLive s b) (fresh : ¬ EdgeTripleActive s a b k) :
      ValidRule s ts (.createEdge a b k)
  | labelEdge (e k a b) (active : KindActive s.kinds k)
      (ends : s.edgeEndpoints e = some (a, b)) (open_ : ¬ EdgeGone s e)
      (src : ¬ NodeGone s a) (dst : ¬ NodeGone s b) (fresh : ¬ EdgeTripleActive s a b k) :
      ValidRule s ts (.labelEdge e k)
  | retireEdge (e) (listed : EdgeListed s e) (open_ : ¬ EdgeGone s e) :
      ValidRule s ts (.retireEdge e)
  | acquireClaim (n h x) (live : NodeLive s n) (future : ts < x)
      (free : ∀ r, LiveLease s ts r → r.node ≠ n) :
      ValidRule s ts (.acquireClaim n h x)
  | retireClaim (c old) (lease : s.leaseOf c = some old) (open_ : ¬ ClaimGone s c) :
      ValidRule s ts (.retireClaim c)
  | transferClaim (o h x old) (lease : s.leaseOf o = some old)
      (open_ : ¬ ClaimGone s o) (node : ¬ NodeGone s old.node)
      (current : ts < old.expiresAt) (future : ts < x) :
      ValidRule s ts (.transferClaim o h x)

structure Valid (s : State KindName) (ts : Timestamp) (op : Op KindName) : Prop where
  fits : opSize op ≤ maxPayload
  idFree : s.lastId.toNat < maxEventId
  clock : s.lastTime ≤ ts
  rule : ValidRule s ts op

theorem maxPayload_value : maxPayload = 16777171 := by decide

theorem firstBroken_none (rs : Rules) :
    firstBroken rs = none ↔ ∀ p ∈ rs, p.2 = false := by
  induction rs with
  | nil => simp [firstBroken]
  | cons p rest ih =>
    rcases p with ⟨r, b⟩
    cases b <;> simp [firstBroken, ih]

theorem firstBroken_some (rs : Rules) (r : Reject) :
    firstBroken rs = some r ↔
      ∃ before after, rs = before ++ (r, true) :: after ∧ ∀ p ∈ before, p.2 = false := by
  induction rs with
  | nil => simp [firstBroken]
  | cons p rest ih =>
    rcases p with ⟨q, b⟩
    cases b with
    | true =>
      constructor
      · intro h
        simp [firstBroken] at h
        exact ⟨[], rest, by simp [h], by simp⟩
      · rintro ⟨before, after, h, hb⟩
        cases before with
        | nil => simp at h; simp [firstBroken, h.1]
        | cons x xs =>
          simp at h
          have := hb x (by simp)
          rw [← h.1] at this
          cases this
    | false =>
      simp only [firstBroken, Bool.false_eq_true, ite_false, ih]
      constructor
      · rintro ⟨before, after, h, hb⟩
        refine ⟨(q, false) :: before, after, by simp [h], ?_⟩
        intro p hp
        rcases List.mem_cons.mp hp with rfl | hp
        · rfl
        · exact hb p hp
      · rintro ⟨before, after, h, hb⟩
        cases before with
        | nil => simp at h
        | cons x xs =>
          simp at h
          exact ⟨xs, after, h.2, fun p hp => hb p (by simp [hp])⟩

theorem step_error_iff (s : State KindName) (ts : Timestamp) (op : Op KindName) (r : Reject) :
    step s ts op = .error r ↔
      ∃ before after, rules s ts op = before ++ (r, true) :: after ∧
        ∀ p ∈ before, p.2 = false := by
  rw [← firstBroken_some]
  unfold step check
  cases firstBroken (rules s ts op) <;> simp

theorem isRetired_node (e : NodeAction) : e.isRetired = true ↔ e = .retire := by
  cases e <;> simp [NodeAction.isRetired]
theorem isRetired_edge {L : Type} (e : EdgeEntry L) : e.isRetired = true ↔ e = .retired := by
  cases e <;> simp [EdgeEntry.isRetired]
theorem isSet_nodeKind (e : NodeKindAction) : e.isSet = true ↔ ∃ v, e = .set v := by
  cases e <;> simp [NodeKindAction.isSet]

theorem kindKnown_iff {L : Type} [DecidableEq L] (ks : List (KindRow L)) (k : L) :
    kindKnown ks k = true ↔ KindListed ks k := by
  simp [kindKnown, KindListed]
theorem kindRetired_iff {L : Type} [DecidableEq L] (ks : List (KindRow L)) (k : L) :
    kindRetired ks k = true ↔ KindIs ks k .retire := by
  simp [kindRetired, KindIs]
theorem kindActive_iff {L : Type} [DecidableEq L] (ks : List (KindRow L)) (k : L) :
    kindActive ks k = true ↔ KindActive ks k := by
  simp [kindActive, KindActive, kindKnown_iff, Bool.and_eq_true, Bool.not_eq_true',
    ← kindRetired_iff]
theorem nodeKnown_iff {L : Type} (s : State L) (n : NodeId) :
    s.nodeKnown n = true ↔ NodeListed s n := by
  simp [State.nodeKnown, NodeListed]
theorem nodeRetired_iff {L : Type} (s : State L) (n : NodeId) :
    s.nodeRetired n = true ↔ NodeGone s n := by
  simp [State.nodeRetired, NodeGone, isRetired_node]
theorem nodeLive_iff {L : Type} (s : State L) (n : NodeId) :
    s.nodeLive n = true ↔ NodeLive s n := by
  constructor
  · intro h
    simp only [State.nodeLive, Bool.and_eq_true, Bool.not_eq_true'] at h
    refine ⟨(nodeKnown_iff s n).mp h.1, ?_⟩
    intro gone
    have : s.nodeRetired n = true := (nodeRetired_iff s n).mpr gone
    simp [this] at h
  · intro h
    simp only [State.nodeLive, Bool.and_eq_true, Bool.not_eq_true']
    refine ⟨(nodeKnown_iff s n).mpr h.1, ?_⟩
    cases hr : s.nodeRetired n
    · rfl
    · exact absurd ((nodeRetired_iff s n).mp hr) h.2
theorem keyKnown_iff (nodes : List NodeRow) (key : String) :
    keyKnown nodes key = true ↔ KeyListed nodes key := by
  simp [keyKnown, KeyListed]
theorem keyRetired_iff (nodes : List NodeRow) (key : String) :
    keyRetired nodes key = true ↔ KeyGone nodes key := by
  simp [keyRetired, KeyGone, isRetired_node]
theorem edgeKnown_iff {L : Type} (s : State L) (e : EdgeId) :
    s.edgeKnown e = true ↔ EdgeListed s e := by
  simp [State.edgeKnown, EdgeListed]
theorem edgeRetired_iff {L : Type} (s : State L) (e : EdgeId) :
    s.edgeRetired e = true ↔ EdgeGone s e := by
  simp [State.edgeRetired, EdgeGone, isRetired_edge]
theorem edgeTripleActive_iff {L : Type} [DecidableEq L] (s : State L) (a b : NodeId) (k : L) :
    s.edgeTripleActive a b k = true ↔ EdgeTripleActive s a b k := Iff.rfl
theorem claimKnown_iff {L : Type} (s : State L) (c : ClaimId) :
    s.claimKnown c = true ↔ ClaimListed s c := by
  simp [State.claimKnown, ClaimListed]
theorem claimRetired_iff {L : Type} (s : State L) (c : ClaimId) :
    s.claimRetired c = true ↔ ClaimGone s c := by
  simp [State.claimRetired, ClaimGone]
theorem nodeHeld_iff {L : Type} (s : State L) (n : NodeId) (ts : Timestamp) :
    s.nodeHeld n ts = false ↔ ∀ r, LiveLease s ts r → r.node ≠ n := by
  rw [← Bool.not_eq_true]
  simp only [State.nodeHeld, LiveLease, List.any_eq_true, Bool.and_eq_true, beq_iff_eq,
    Bool.not_eq_true', decide_eq_true_eq, ← Bool.not_eq_true, claimRetired_iff]
  constructor
  · intro h r hr hn
    exact h ⟨r, hr.1, ⟨⟨hn, hr.2.1⟩, hr.2.2.1⟩, hr.2.2.2⟩
  · rintro h ⟨r, hm, ⟨⟨hn, hs⟩, hg⟩, ht⟩
    exact h r ⟨hm, hs, hg, ht⟩ hn

theorem not_iff_false {b : Bool} {p : Prop} (h : b = true ↔ p) : b = false ↔ ¬ p := by
  rw [← h]; cases b <;> simp

theorem listed_of_kindIs {L : Type} {ks : List (KindRow L)} {k : L} {a : KindAction}
    (h : KindIs ks k a) : KindListed ks k := by
  obtain ⟨r, hr, hk, _⟩ := h
  exact ⟨r, hr, hk⟩

theorem edgeEndpoints_some {L : Type} {s : State L} {e : EdgeId} {a b : NodeId}
    (h : s.edgeEndpoints e = some (a, b)) : ∃ r ∈ s.edges, r.edge = e ∧ r.src = a ∧ r.dst = b := by
  simp only [State.edgeEndpoints, Option.map_eq_some_iff, Prod.mk.injEq] at h
  obtain ⟨r, h1, h2⟩ := h
  exact ⟨r, List.mem_of_find?_eq_some h1, by simpa using List.find?_some h1, h2⟩

theorem edgeEndpoints_of_listed {L : Type} {s : State L} {e : EdgeId} (h : EdgeListed s e) :
    ∃ a b, s.edgeEndpoints e = some (a, b) := by
  obtain ⟨r, hr, he⟩ := h
  obtain ⟨q, hq⟩ := Option.isSome_iff_exists.mp
    (List.find?_isSome (p := fun r : EdgeRow L => r.edge == e).mpr ⟨r, hr, by simp [he]⟩)
  exact ⟨q.src, q.dst, by simp [State.edgeEndpoints, hq]⟩

theorem keyRules_false_create (s : State KindName) (key : Option String) (k : KindName)
    (v : Option String) :
    (∀ p ∈ keyRules s.nodes (.createNode key k v), p.2 = false) ↔
      emptyKey key = false ∧ (∀ name, key = some name → ¬ KeyGone s.nodes name) ∧
        (∀ name, key = some name → ¬ KeyListed s.nodes name) := by
  simp only [keyRules, List.mem_cons, List.not_mem_nil, or_false, forall_eq_or_imp, forall_eq]
  constructor
  · rintro ⟨h1, h2, h3⟩
    refine ⟨h1, ?_, ?_⟩
    · intro name hk
      subst hk
      exact (not_iff_false (keyRetired_iff _ _)).mp h2
    · intro name hk
      subst hk
      exact (not_iff_false (keyKnown_iff _ _)).mp h3
  · rintro ⟨h1, h2, h3⟩
    refine ⟨h1, ?_, ?_⟩
    · cases key with
      | none => rfl
      | some name => exact (not_iff_false (keyRetired_iff _ _)).mpr (h2 name rfl)
    · cases key with
      | none => rfl
      | some name => exact (not_iff_false (keyKnown_iff _ _)).mpr (h3 name rfl)

theorem check_none_iff_valid (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    check s ts op = none ↔ Valid s ts op := by
  have split : check s ts op = none ↔
      (opSize op ≤ maxPayload ∧ s.lastId.toNat < maxEventId ∧ s.lastTime ≤ ts) ∧
      ((∀ p ∈ keyRules s.nodes op, p.2 = false) ∧
        (∀ p ∈ kindRules s.kinds op, p.2 = false) ∧
          ∀ p ∈ graphRules s ts op, p.2 = false) := by
    unfold check rules
    rw [firstBroken_none]
    simp only [List.mem_append, limitRules, or_imp, forall_and]
    simp [and_assoc]
  have rule : ((∀ p ∈ keyRules s.nodes op, p.2 = false) ∧
      (∀ p ∈ kindRules s.kinds op, p.2 = false) ∧
        ∀ p ∈ graphRules s ts op, p.2 = false) ↔ ValidRule s ts op := by
    cases op with
    | addKind k =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', not_iff_false (kindRetired_iff _ _),
        not_iff_false (kindKnown_iff _ _)]
      constructor
      · intro hokh
        rcases hokh.2.1 with ⟨hok, _, h⟩
        exact .addKind _ hok h
      · rintro ⟨⟩; rename_i hok h
        exact ⟨by simp, ⟨hok, fun hh => h (listed_of_kindIs hh), h⟩, by simp⟩
    | retireKind k =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', not_iff_false (kindRetired_iff _ _),
        kindKnown_iff]
      constructor
      · intro hokh
        rcases hokh.2.1 with ⟨hok, h, h2⟩
        exact .retireKind _ hok ⟨h, h2⟩
      · rintro ⟨⟩; rename_i hok h; exact ⟨by simp, ⟨hok, h.1, h.2⟩, by simp⟩
    | createNode key k v =>
      simp only [kindRules, graphRules, List.mem_cons, List.not_mem_nil, or_false, forall_eq,
        Bool.not_eq_false', kindActive_iff]
      constructor
      · rintro ⟨hk, h, _⟩
        obtain ⟨hok, _, hfresh⟩ := (keyRules_false_create s key k v).mp hk
        exact .createNode _ _ _ hok hfresh h
      · intro h; cases h with
        | createNode _ _ _ hok hfresh h =>
          refine ⟨(keyRules_false_create s key k v).mpr ⟨hok, ?_, hfresh⟩, h, by simp⟩
          intro name heq hn
          rcases hn with ⟨r, hr, ha, _⟩
          exact hfresh name heq ⟨r, hr, ha⟩
    | setNodeKind n k v =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', kindActive_iff,
        not_iff_false (nodeRetired_iff _ _), nodeKnown_iff]
      constructor
      · rintro ⟨_, h, h2⟩; exact .setNodeKind _ _ _ h h2
      · intro h; cases h with
        | setNodeKind _ _ _ h h2 => exact ⟨by simp, h, h2⟩
    | unsetNodeKind n k =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', not_iff_false (nodeRetired_iff _ _),
        nodeKnown_iff, NodeKindPresent]
      constructor
      · rintro ⟨_, _, h1, h2, h3⟩; exact .unsetNodeKind _ _ ⟨h1, h2⟩ h3
      · intro h; cases h with
        | unsetNodeKind _ _ h1 h3 => exact ⟨by simp, by simp, h1.1, h1.2, h3⟩
    | retireNode n =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', not_iff_false (nodeRetired_iff _ _),
        nodeKnown_iff]
      constructor
      · rintro ⟨_, _, h⟩; exact .retireNode _ h
      · intro h; cases h with
        | retireNode _ h => exact ⟨by simp, by simp, h⟩
    | createEdge a b k =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.or_eq_false_iff, Bool.not_eq_false', kindActive_iff,
        not_iff_false (nodeRetired_iff _ _), nodeKnown_iff,
        not_iff_false (edgeTripleActive_iff _ _ _ _)]
      constructor
      · rintro ⟨_, h, ⟨h2, h3⟩, ⟨h4, h5⟩, h6⟩
        exact .createEdge _ _ _ h ⟨h2, h4⟩ ⟨h3, h5⟩ h6
      · intro h; cases h with
        | createEdge _ _ _ h h2 h3 h6 => exact ⟨by simp, h, ⟨h2.1, h3.1⟩, ⟨h2.2, h3.2⟩, h6⟩
    | labelEdge e k =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', kindActive_iff,
        not_iff_false (edgeRetired_iff _ _), edgeKnown_iff]
      constructor
      · rintro ⟨_, h, h1, h2, h3, h4⟩
        obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed h1
        simp only [State.storedEndpointRetired, ends, Bool.or_eq_false_iff,
          not_iff_false (nodeRetired_iff _ _)] at h3
        have hf : ¬ EdgeTripleActive s a b k := by
          simp only [ends] at h4
          exact (not_iff_false (edgeTripleActive_iff _ _ _ _)).mp h4
        exact .labelEdge _ _ a b h ends h2 h3.1 h3.2 hf
      · intro h; cases h with
        | labelEdge _ _ a b h ends h2 h3 h4 hf =>
          obtain ⟨r, hr, he, _⟩ := edgeEndpoints_some ends
          refine ⟨by simp, h, ⟨r, hr, he⟩, h2, ?_, ?_⟩
          · simp only [State.storedEndpointRetired, ends, Bool.or_eq_false_iff,
              not_iff_false (nodeRetired_iff _ _)]
            exact ⟨h3, h4⟩
          · simp only [ends]
            exact (not_iff_false (edgeTripleActive_iff _ _ _ _)).mpr hf
    | retireEdge e =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', not_iff_false (edgeRetired_iff _ _),
        edgeKnown_iff]
      constructor
      · rintro ⟨_, _, h1, h2⟩; exact .retireEdge _ h1 h2
      · intro h; cases h with
        | retireEdge _ h1 h2 => exact ⟨by simp, by simp, h1, h2⟩
    | acquireClaim n h x =>
      simp only [kindRules, keyRules, graphRules, List.mem_cons, List.not_mem_nil, or_false,
        forall_eq_or_imp, forall_eq, Bool.not_eq_false', not_iff_false (nodeRetired_iff _ _),
        nodeKnown_iff, nodeHeld_iff, decide_eq_false_iff_not, Int.not_le]
      constructor
      · rintro ⟨_, _, h1, h2, h3, h4⟩; exact .acquireClaim _ _ _ ⟨h1, h2⟩ h3 h4
      · intro h; cases h with
        | acquireClaim _ _ _ h1 h3 h4 => exact ⟨by simp, by simp, h1.1, h1.2, h3, h4⟩
    | retireClaim c =>
      cases hl : s.leaseOf c with
      | none =>
        simp only [kindRules, keyRules, graphRules, hl]
        constructor
        · rintro ⟨_, _, h⟩; simp at h
        · intro h; cases h; simp_all
      | some old =>
        simp only [kindRules, keyRules, graphRules, hl, List.mem_cons, List.not_mem_nil, or_false,
          forall_eq, not_iff_false (claimRetired_iff _ _)]
        constructor
        · rintro ⟨_, _, h⟩; exact .retireClaim _ _ hl h
        · intro h; cases h; exact ⟨by simp, by simp, by assumption⟩
    | transferClaim o h x =>
      cases hl : s.leaseOf o with
      | none =>
        simp only [kindRules, keyRules, graphRules, hl]
        constructor
        · rintro ⟨_, _, h⟩; simp at h
        · intro h; cases h; simp_all
      | some old =>
        simp only [kindRules, keyRules, graphRules, hl, List.mem_cons, List.not_mem_nil, or_false,
          forall_eq_or_imp, forall_eq, not_iff_false (claimRetired_iff _ _),
          not_iff_false (nodeRetired_iff _ _), decide_eq_false_iff_not, Int.not_le]
        constructor
        · rintro ⟨_, _, h1, h2, h3, h4⟩; exact .transferClaim _ _ _ _ hl h1 h2 h3 h4
        · intro h; cases h with
          | transferClaim _ _ _ old' hl' h1 h2 h3 h4 =>
            rw [hl] at hl'; cases hl'; exact ⟨by simp, by simp, h1, h2, h3, h4⟩
  rw [split, rule]
  exact ⟨fun ⟨⟨a, b, c⟩, d⟩ => ⟨a, b, c, d⟩, fun ⟨a, b, c, d⟩ => ⟨⟨a, b, c⟩, d⟩⟩

theorem step_ok_iff (s s' : State KindName) (ts : Timestamp) (op : Op KindName) :
    step s ts op = .ok s' ↔ Valid s ts op ∧ s' = apply s ts op := by
  rw [← check_none_iff_valid]
  unfold step
  cases check s ts op <;> simp [eq_comm]

theorem step_succeeds_iff_valid (s : State KindName) (ts : Timestamp) (op : Op KindName) :
    (∃ s', step s ts op = .ok s') ↔ Valid s ts op := by
  simp [step_ok_iff]

def EventsDense (es : List Event) : Prop :=
  es.map (fun e => e.id.toNat) = (List.range' 1 es.length).reverse

def TimesOrdered (es : List Event) : Prop :=
  es.Pairwise fun newer older => older.time ≤ newer.time

def RowsSortedBy {α : Type} (id : α → EventId) (rows : List α) : Prop :=
  rows.Pairwise fun newer older => (id older).toNat < (id newer).toNat

structure Inv (s : State KindName) : Prop where
  started : s.events ≠ []
  dense : EventsDense s.events
  ordered : TimesOrdered s.events
  bounded : s.lastId.toNat ≤ maxEventId
  kindIds : ∀ r ∈ s.kinds, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  nodeIds : ∀ r ∈ s.nodes, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  nodeKindIds : ∀ r ∈ s.nodeKinds, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  edgeIds : ∀ r ∈ s.edges, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  claimIds : ∀ r ∈ s.claims, 1 < r.eventId.toNat ∧ r.eventId.toNat ≤ s.lastId.toNat
  noEmptyKind : ∀ r ∈ s.kinds, validKind r.kind = true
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
  nodeKindRowsSorted : RowsSortedBy (fun r : NodeKindRow KindName => r.eventId) s.nodeKinds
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

theorem genesis_inv (t0 : Timestamp) : Inv (genesis t0 : State KindName) := by
  constructor <;> simp [genesis, EventsDense, TimesOrdered, RowsSortedBy, State.lastId, maxEventId]

theorem dense_cons (es : List Event) (id : EventId) (ts : Timestamp) (h : EventsDense es)
    (hid : id.toNat = es.length + 1) : EventsDense (⟨id, ts⟩ :: es) := by
  unfold EventsDense at *
  simp only [List.map_cons, h, List.length_cons, hid]
  rw [List.range'_concat]
  simp [Nat.add_comm]

theorem lastId_length {L : Type} (s : State L) (h : EventsDense s.events) :
    s.lastId.toNat = s.events.length := by
  unfold EventsDense at h
  unfold State.lastId
  cases he : s.events with
  | nil => rfl
  | cons e rest =>
    rw [he] at h
    simp only [List.map_cons, List.length_cons] at h
    rw [List.range'_concat] at h
    simp at h
    simp [h.1, Nat.add_comm]

theorem time_le_last {L : Type} (s : State L) (h : TimesOrdered s.events) :
    ∀ e ∈ s.events, e.time ≤ s.lastTime := by
  intro e he
  unfold State.lastTime
  cases hs : s.events with
  | nil => simp [hs] at he
  | cons x xs =>
    simp only [hs, TimesOrdered, List.pairwise_cons] at h
    rcases List.mem_cons.mp (hs ▸ he) with rfl | hm
    · exact Int.le_refl _
    · exact h.1 e hm

theorem pairwise_split {α : Type} {R : α → α → Prop} {l : List α} (h : l.Pairwise R) {a b : α}
    (ha : a ∈ l) (hb : b ∈ l) : a = b ∨ R a b ∨ R b a := by
  induction h with
  | nil => simp at ha
  | cons hx _ ih =>
    rcases List.mem_cons.mp ha with rfl | ha' <;> rcases List.mem_cons.mp hb with rfl | hb'
    · exact .inl rfl
    · exact .inr (.inl (hx b hb'))
    · exact .inr (.inr (hx a ha'))
    · exact ih ha' hb'

theorem leaseOf_some {L : Type} {s : State L} {c : ClaimId} {old : ClaimRow}
    (h : s.leaseOf c = some old) : old ∈ s.claims ∧ old.claim = c ∧ old.status = .leased := by
  have h1 := List.mem_of_find?_eq_some h
  have h2 := List.find?_some h
  simp at h2
  exact ⟨h1, h2.1, h2.2⟩

theorem mem_after_retire {L : Type} {s : State L} {c : ClaimId}
    (h : ¬ ClaimGone s c) {r : ClaimRow} (hr : r ∈ s.claims) (hc : r.claim = c) :
    r.status = .leased := by
  cases hs : r.status with
  | leased => rfl
  | retired => exact absurd ⟨r, hr, hc, hs⟩ h

theorem claimGone_mono {L : Type} {s : State L} {c : ClaimId} {rows : List ClaimRow}
    (h : ClaimGone s c) : ClaimGone { s with claims := rows ++ s.claims } c := by
  obtain ⟨r, hr, h2⟩ := h
  exact ⟨r, by simp [hr], h2⟩

theorem ids_mono {n m : Nat} {α : Type} {f : α → Nat} {l : List α} (hnm : n ≤ m)
    (h : ∀ r ∈ l, 1 < f r ∧ f r ≤ n) : ∀ r ∈ l, 1 < f r ∧ f r ≤ m :=
  fun r hr => ⟨(h r hr).1, Nat.le_trans (h r hr).2 hnm⟩

theorem lastId_pos (s : State KindName) (h : Inv s) : 1 ≤ s.lastId.toNat := by
  rw [lastId_length s h.dense]
  exact Nat.succ_le_of_lt (List.length_pos_iff.mpr h.started)

theorem nextId_toNat {L : Type} (s : State L) (room : s.lastId.toNat < maxEventId) :
    (s.lastId + 1).toNat = s.lastId.toNat + 1 := by
  have top : maxEventId + 1 < 2 ^ 64 := by decide
  rw [UInt64.toNat_add]
  exact Nat.mod_eq_of_lt (Nat.lt_trans (Nat.succ_lt_succ room) top)

theorem node_id_bound (s : State KindName) (h : Inv s) :
    ∀ r ∈ s.nodes, 1 < r.node.toNat ∧ r.node.toNat ≤ s.lastId.toNat := by
  intro r hr
  obtain ⟨b, hb, hn, _, he⟩ := h.nodeBorn r hr
  rw [← hn, ← he]
  exact h.nodeIds b hb

theorem edge_id_bound (s : State KindName) (h : Inv s) :
    ∀ r ∈ s.edges, 1 < r.edge.toNat ∧ r.edge.toNat ≤ s.lastId.toNat := by
  intro r hr
  obtain ⟨b, hb, hn, _, he⟩ := h.edgeBorn r hr
  rw [← hn, ← he]
  exact h.edgeIds b hb

theorem claim_id_bound (s : State KindName) (h : Inv s) :
    ∀ r ∈ s.claims, 1 < r.claim.toNat ∧ r.claim.toNat ≤ s.lastId.toNat := by
  intro r hr
  obtain ⟨b, hb, hc, hs⟩ := h.claimBorn r hr
  rw [← hc, h.claimNamed b hb hs]
  exact h.claimIds b hb

theorem next_id_fresh (s : State KindName) (h : Inv s)
    (room : s.lastId.toNat < maxEventId) :
    ¬ NodeListed s (s.lastId + 1) ∧ ¬ EdgeListed s (s.lastId + 1) ∧
      ¬ ClaimListed s (s.lastId + 1) := by
  have hn := nextId_toNat s room
  refine ⟨?_, ?_, ?_⟩ <;> rintro ⟨r, hr, hc⟩
  · have := (node_id_bound s h r hr).2
    rw [hc, hn] at this
    omega
  · have := (edge_id_bound s h r hr).2
    rw [hc, hn] at this
    omega
  · have := (claim_id_bound s h r hr).2
    rw [hc, hn] at this
    omega

theorem unassigned_id_unknown (s : State KindName) (h : Inv s) (id : UInt64)
    (outside : id.toNat ≤ 1 ∨ s.lastId.toNat < id.toNat) :
    s.nodeKnown id = false ∧ s.edgeKnown id = false ∧
      s.leaseOf id = none := by
  refine ⟨(not_iff_false (nodeKnown_iff _ _)).mpr ?_, (not_iff_false (edgeKnown_iff _ _)).mpr ?_, ?_⟩
  · rintro ⟨r, hr, rfl⟩
    have := node_id_bound s h r hr
    omega
  · rintro ⟨r, hr, rfl⟩
    have := edge_id_bound s h r hr
    omega
  · cases hl : s.leaseOf id with
    | none => rfl
    | some old =>
      obtain ⟨hr, rfl, _⟩ := leaseOf_some hl
      have := claim_id_bound s h old hr
      omega

theorem nodeHasKind_false_of_retired {L : Type} [DecidableEq L] (s : State L) (n : NodeId) (k : L)
    (h : s.nodeRetired n = true) : s.nodeHasKind n k = false := by
  simp [State.nodeHasKind, State.nodeLive, h]

theorem currentEdgeKind_none_of_retired {L : Type} (s : State L) (e : EdgeId)
    (h : s.edgeRetired e = true) : s.currentEdgeKind e = none := by
  unfold State.currentEdgeKind
  split
  · split <;> simp [h]
  · rfl

theorem rows_sorted_cons {α : Type} (id : α → EventId) (r : α) (rows : List α)
    (hs : RowsSortedBy id rows) (hlt : ∀ q ∈ rows, (id q).toNat < (id r).toNat) :
    RowsSortedBy id (r :: rows) :=
  List.pairwise_cons.mpr ⟨hlt, hs⟩

theorem edge_ends_of_same (s : State KindName) (h : Inv s) {r1 r2 : EdgeRow KindName}
    (h1 : r1 ∈ s.edges) (h2 : r2 ∈ s.edges) (same : r1.edge = r2.edge) :
    r1.src = r2.src ∧ r1.dst = r2.dst := by
  rcases pairwise_split h.edgeLife h1 h2 with e | pw | pw
  · subst e; exact ⟨rfl, rfl⟩
  · exact (pw same).2
  · exact ⟨(pw same.symm).2.1.symm, (pw same.symm).2.2.symm⟩

theorem apply_inv (s : State KindName) (ts : Timestamp) (op : Op KindName)
    (h : Inv s) (hv : Valid s ts op) : Inv (apply s ts op) := by
  have hpos := lastId_pos s h
  have hlen := lastId_length s h.dense
  have next := nextId_toNat s hv.idFree
  have started : (apply s ts op).events ≠ [] := by simp [apply]
  have dense : EventsDense (apply s ts op).events := by
    simp only [apply]; exact dense_cons _ _ _ h.dense (by rw [next, hlen])
  have ordered : TimesOrdered (apply s ts op).events := by
    simp only [apply, TimesOrdered, List.pairwise_cons]
    exact ⟨fun e he => Int.le_trans (time_le_last s h.ordered e he) hv.clock, h.ordered⟩
  have lid : (apply s ts op).lastId = s.lastId + 1 := rfl
  have bounded : (apply s ts op).lastId.toNat ≤ maxEventId := by
    rw [lid, next]; exact hv.idFree
  have grow : s.lastId.toNat ≤ (s.lastId + 1).toNat := by rw [next]; exact Nat.le_succ _
  have kI := ids_mono (f := fun r : KindRow KindName => r.eventId.toNat) grow h.kindIds
  have nI := ids_mono (f := fun r : NodeRow => r.eventId.toNat) grow h.nodeIds
  have nkI := ids_mono (f := fun r : NodeKindRow KindName => r.eventId.toNat) grow h.nodeKindIds
  have eI := ids_mono (f := fun r : EdgeRow KindName => r.eventId.toNat) grow h.edgeIds
  have cI := ids_mono (f := fun r : ClaimRow => r.eventId.toNat) grow h.claimIds
  have new : 1 < (s.lastId + 1).toNat ∧ (s.lastId + 1).toNat ≤ (s.lastId + 1).toNat :=
    ⟨by rw [next]; exact Nat.lt_succ_of_le hpos, Nat.le_refl _⟩
  obtain ⟨freshNode, freshEdge, freshClaim⟩ := next_id_fresh s h hv.idFree
  have older : s.claims.Pairwise fun newer older =>
      newer.status = .leased → older.status = .leased → newer.node = older.node →
        ClaimGone s older.claim ∨ older.expiresAt ≤ ts :=
    h.oneLease.imp fun hh a b c => (hh a b c).imp id fun x => Int.le_trans x hv.clock
  have nLt : ∀ r ∈ s.nodes, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (h.nodeIds r hr).2; omega
  have nkLt : ∀ r ∈ s.nodeKinds, r.eventId.toNat < (s.lastId + 1).toNat := fun r hr => by
    have := (h.nodeKindIds r hr).2; omega
  cases hv.rule with
  | addKind k ok unused =>
    refine ⟨started, dense, ordered, bounded, ?_, nI, nkI, eI, cI, ?_, h.noEmptyKey, h.uniqueKey, ?_, ?_,
      ?_, ?_, h.nodeLife, h.nodeBorn, h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted,
      h.edgeLife, h.edgeBorn, h.edgeEnds, h.uniqueActiveEdge, h.claimLife, h.claimBorn, h.claimNamed,
      h.claimNodes, older⟩
    · intro r hr
      have hr : r ∈ (⟨s.lastId + 1, k, .add⟩ :: s.kinds) := by simpa [apply, applyKinds] using hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact kI r hr
    · intro r hr
      have hr : r ∈ (⟨s.lastId + 1, k, .add⟩ :: s.kinds) := by simpa [apply, applyKinds] using hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ok
      · exact h.noEmptyKind r hr
    · refine List.pairwise_cons.mpr ⟨?_, h.kindLife⟩
      intro r hr hk
      exact absurd ⟨r, hr, hk.symm⟩ unused
    · intro r hr
      have hr : r ∈ (⟨s.lastId + 1, k, .add⟩ :: s.kinds) := by simpa [apply, applyKinds] using hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨_, List.mem_cons_self .., rfl, rfl⟩
      · obtain ⟨b, hb, h2⟩ := h.kindBorn r hr
        exact ⟨b, List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr
      obtain ⟨b, hb, h2⟩ := h.nodeKindsListed r hr
      exact ⟨b, List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr k' he
      obtain ⟨b, hb, h2⟩ := h.edgeKinds r hr k' he
      exact ⟨b, List.mem_cons_of_mem _ hb, h2⟩
  | retireKind k ok active =>
    refine ⟨started, dense, ordered, bounded, ?_, nI, nkI, eI, cI, ?_, h.noEmptyKey, h.uniqueKey, ?_, ?_,
      ?_, ?_, h.nodeLife, h.nodeBorn, h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted,
      h.edgeLife, h.edgeBorn, h.edgeEnds, h.uniqueActiveEdge, h.claimLife, h.claimBorn, h.claimNamed,
      h.claimNodes, older⟩
    · intro r hr
      have hr : r ∈ (⟨s.lastId + 1, k, .retire⟩ :: s.kinds) := by simpa [apply, applyKinds] using hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact kI r hr
    · intro r hr
      have hr : r ∈ (⟨s.lastId + 1, k, .retire⟩ :: s.kinds) := by simpa [apply, applyKinds] using hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ok
      · exact h.noEmptyKind r hr
    · refine List.pairwise_cons.mpr ⟨?_, h.kindLife⟩
      intro r hr hk
      refine ⟨rfl, ?_⟩
      cases ha : r.action with
      | add => rfl
      | retire => exact absurd ⟨r, hr, hk.symm, ha⟩ active.2
    · intro r hr
      have hr : r ∈ (⟨s.lastId + 1, k, .retire⟩ :: s.kinds) := by simpa [apply, applyKinds] using hr
      rcases List.mem_cons.mp hr with rfl | hr
      · obtain ⟨r, hr, hk⟩ := active.1
        obtain ⟨b, hb, h2, h3⟩ := h.kindBorn r hr
        exact ⟨b, List.mem_cons_of_mem _ hb, h2.trans hk, h3⟩
      · obtain ⟨b, hb, h2⟩ := h.kindBorn r hr
        exact ⟨b, List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr
      obtain ⟨b, hb, h2⟩ := h.nodeKindsListed r hr
      exact ⟨b, List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr k' he
      obtain ⟨b, hb, h2⟩ := h.edgeKinds r hr k' he
      exact ⟨b, List.mem_cons_of_mem _ hb, h2⟩
  | createNode key k v keyOk keyFresh active =>
    have nodes' : (apply s ts (.createNode key k v)).nodes =
        ⟨s.lastId + 1, s.lastId + 1, .create key⟩ :: s.nodes := by simp [apply, applyNodes]
    have nks' : (apply s ts (.createNode key k v)).nodeKinds =
        ⟨s.lastId + 1, s.lastId + 1, k, .set v⟩ :: s.nodeKinds := by simp [apply, applyNodeKinds]
    have edges' : (apply s ts (.createNode key k v)).edges = s.edges := by simp [apply, applyEdges]
    have claims' : (apply s ts (.createNode key k v)).claims = s.claims := by simp [apply, applyClaims]
    have up : ∀ m, NodeListed s m → NodeListed (apply s ts (.createNode key k v)) m := by
      intro m hm; rw [NodeListed, nodes']; obtain ⟨r, hr, hn⟩ := hm
      exact ⟨r, List.mem_cons_of_mem _ hr, hn⟩
    refine ⟨started, dense, ordered, bounded, kI, ?_, ?_, eI, cI, h.noEmptyKind, ?_, ?_, h.kindLife,
      h.kindBorn, ?_, h.edgeKinds, ?_, ?_, ?_, ?_, ?_, h.edgeLife, h.edgeBorn, ?_, ?_, h.claimLife,
      h.claimBorn, h.claimNamed, ?_, ?_⟩
    · intro r hr; rw [nodes'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact nI r hr
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact nkI r hr
    · intro r hr key' he; rw [nodes'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have hk : key = some key' := by cases he; rfl
        rw [hk] at keyOk
        intro hempty
        simp [emptyKey, hempty] at keyOk
      · exact h.noEmptyKey r hr key' he
    · rw [nodes']; refine List.pairwise_cons.mpr ⟨?_, h.uniqueKey⟩
      intro r hr
      intro name hnew
      have hk : key = some name := by cases hnew; rfl
      intro hold
      exact keyFresh name hk ⟨r, hr, hold⟩
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact active.1
      · exact h.nodeKindsListed r hr
    · rw [nodes']; refine List.pairwise_cons.mpr ⟨?_, h.nodeLife⟩
      intro r hr hn _
      exact freshNode ⟨r, hr, hn.symm⟩
    · intro r hr; rw [nodes'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨_, List.mem_cons_self .., rfl, by simp, rfl⟩
      · obtain ⟨b, hb, h2⟩ := h.nodeBorn r hr
        exact ⟨b, by rw [nodes']; exact List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨⟨s.lastId + 1, s.lastId + 1, .create key⟩, by rw [nodes']; simp, rfl⟩
      · exact up _ (h.nodeKindNodes r hr)
    · rw [nodes']; exact rows_sorted_cons _ _ _ h.nodeRowsSorted nLt
    · rw [nks']; exact rows_sorted_cons _ _ _ h.nodeKindRowsSorted nkLt
    · intro r hr; rw [edges'] at hr
      exact ⟨up _ (h.edgeEnds r hr).1, up _ (h.edgeEnds r hr).2⟩
    · intro r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs hd hk hne
      rw [edges'] at hr1 hr2
      have ret : (apply s ts (.createNode key k v)).edgeRetired = s.edgeRetired := by
        funext e; simp [State.edgeRetired, edges']
      have ck : (apply s ts (.createNode key k v)).currentEdgeKind = s.currentEdgeKind := by
        funext e; simp [State.currentEdgeKind, State.edgeRetired, edges']
      rw [ret] at hg1 hg2; rw [ck] at hk hne
      exact h.uniqueActiveEdge r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs hd hk hne
    · intro r hr; rw [claims'] at hr; exact up _ (h.claimNodes r hr)
    · rw [claims']; exact older.imp fun hh a b c => (hh a b c).imp (fun g => by
        obtain ⟨q, hq, hqc, hqs⟩ := g
        exact ⟨q, by rw [claims']; exact hq, hqc, hqs⟩) id
  | setNodeKind n k v active live =>
    have nks' : (apply s ts (.setNodeKind n k v)).nodeKinds =
        ⟨s.lastId + 1, n, k, .set v⟩ :: s.nodeKinds := by simp [apply, applyNodeKinds]
    refine ⟨started, dense, ordered, bounded, kI, nI, ?_, eI, cI, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, ?_, h.edgeKinds, h.nodeLife, h.nodeBorn, ?_,
      h.nodeRowsSorted, ?_, h.edgeLife, h.edgeBorn, h.edgeEnds, h.uniqueActiveEdge, h.claimLife,
      h.claimBorn, h.claimNamed, h.claimNodes, older⟩
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact nkI r hr
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact active.1
      · exact h.nodeKindsListed r hr
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact live.1
      · exact h.nodeKindNodes r hr
    · rw [nks']; exact rows_sorted_cons _ _ _ h.nodeKindRowsSorted nkLt
  | unsetNodeKind n k live present =>
    have nks' : (apply s ts (.unsetNodeKind n k)).nodeKinds =
        ⟨s.lastId + 1, n, k, .unset⟩ :: s.nodeKinds := by simp [apply, applyNodeKinds]
    refine ⟨started, dense, ordered, bounded, kI, nI, ?_, eI, cI, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, ?_, h.edgeKinds, h.nodeLife, h.nodeBorn, ?_,
      h.nodeRowsSorted, ?_, h.edgeLife, h.edgeBorn, h.edgeEnds, h.uniqueActiveEdge, h.claimLife,
      h.claimBorn, h.claimNamed, h.claimNodes, older⟩
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact nkI r hr
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have hp : s.nodeHasKind n k = true := present
        simp only [State.nodeHasKind, Bool.and_eq_true] at hp
        cases hl : s.latestNodeKind n k with
        | none => simp [hl] at hp
        | some row =>
          have hknd : row.kind = k := by
            have := List.find?_some hl
            simp at this
            exact this.2
          obtain ⟨b, hb, hk⟩ := h.nodeKindsListed row (List.mem_of_find?_eq_some hl)
          exact ⟨b, by simpa [apply, applyKinds] using hb, hk.trans hknd⟩
      · exact h.nodeKindsListed r hr
    · intro r hr; rw [nks'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact live.1
      · exact h.nodeKindNodes r hr
    · rw [nks']; exact rows_sorted_cons _ _ _ h.nodeKindRowsSorted nkLt
  | retireNode n live =>
    have nodes' : (apply s ts (.retireNode n)).nodes =
        ⟨s.lastId + 1, n, .retire⟩ :: s.nodes := by simp [apply, applyNodes]
    have edges' : (apply s ts (.retireNode n)).edges = s.edges := by simp [apply, applyEdges]
    have up : ∀ m, NodeListed s m → NodeListed (apply s ts (.retireNode n)) m := by
      intro m hm; rw [NodeListed, nodes']; obtain ⟨r, hr, hn⟩ := hm
      exact ⟨r, List.mem_cons_of_mem _ hr, hn⟩
    refine ⟨started, dense, ordered, bounded, kI, ?_, nkI, eI, cI, h.noEmptyKind, ?_, ?_, h.kindLife,
      h.kindBorn, h.nodeKindsListed, h.edgeKinds, ?_, ?_, ?_, ?_, h.nodeKindRowsSorted, h.edgeLife,
      h.edgeBorn, ?_, ?_, h.claimLife, h.claimBorn, h.claimNamed, ?_, older⟩
    · intro r hr; rw [nodes'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact nI r hr
    · intro r hr key he; rw [nodes'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · cases he
      · exact h.noEmptyKey r hr key he
    · rw [nodes']; refine List.pairwise_cons.mpr ⟨?_, h.uniqueKey⟩
      intro r hr name hnew; cases hnew
    · rw [nodes']; refine List.pairwise_cons.mpr ⟨?_, h.nodeLife⟩
      intro r hr hn he
      exact live.2 ⟨r, hr, hn.symm, he⟩
    · intro r hr; rw [nodes'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · obtain ⟨q, hq, hn⟩ := live.1
        obtain ⟨b, hb, h2, h3⟩ := h.nodeBorn q hq
        exact ⟨b, by rw [nodes']; exact List.mem_cons_of_mem _ hb, h2.trans hn, h3⟩
      · obtain ⟨b, hb, h2⟩ := h.nodeBorn r hr
        exact ⟨b, by rw [nodes']; exact List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr
      obtain ⟨q, hq, hn⟩ := h.nodeKindNodes r hr
      exact ⟨q, by rw [nodes']; exact List.mem_cons_of_mem _ hq, hn⟩
    · rw [nodes']; exact rows_sorted_cons _ _ _ h.nodeRowsSorted nLt
    · intro r hr; rw [edges'] at hr
      exact ⟨up _ (h.edgeEnds r hr).1, up _ (h.edgeEnds r hr).2⟩
    · intro r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs hd hk hne
      have hr1 : r1 ∈ s.edges := by simpa [edges'] using hr1
      have hr2 : r2 ∈ s.edges := by simpa [edges'] using hr2
      have ret : (apply s ts (.retireNode n)).edgeRetired = s.edgeRetired := by
        funext e; simp [State.edgeRetired, edges']
      have ck : (apply s ts (.retireNode n)).currentEdgeKind = s.currentEdgeKind := by
        funext e; simp [State.currentEdgeKind, State.edgeRetired, edges']
      rw [ret] at hg1 hg2; rw [ck] at hk hne
      exact h.uniqueActiveEdge r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs hd hk hne
    · intro r hr
      have hr : r ∈ s.claims := by simpa [apply, applyClaims] using hr
      exact up _ (h.claimNodes r hr)
  | createEdge a b k active src dst freshT =>
    have edges' : (apply s ts (.createEdge a b k)).edges =
        ⟨s.lastId + 1, s.lastId + 1, a, b, .linked k⟩ :: s.edges := by simp [apply, applyEdges]
    have freshE : ∀ r ∈ s.edges, r.edge ≠ s.lastId + 1 := by
      intro r hr eq; exact freshEdge ⟨r, hr, eq⟩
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
    refine ⟨started, dense, ordered, bounded, kI, nI, nkI, ?_, cI, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, h.nodeKindsListed, ?_, h.nodeLife, h.nodeBorn,
      h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted, ?_, ?_, ?_, ?_, h.claimLife,
      h.claimBorn, h.claimNamed, h.claimNodes, older⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact eI r hr
    · intro r hr k' he; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · cases he; exact active.1
      · exact h.edgeKinds r hr k' he
    · rw [edges']; refine List.pairwise_cons.mpr ⟨?_, h.edgeLife⟩
      intro r hr hn
      exact absurd ⟨r, hr, hn.symm⟩ freshEdge
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨_, by rw [edges']; simp, rfl, by simp, rfl⟩
      · obtain ⟨q, hq, h2⟩ := h.edgeBorn r hr
        exact ⟨q, by rw [edges']; exact List.mem_cons_of_mem _ hq, h2⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨src.1, dst.1⟩
      · exact h.edgeEnds r hr
    · intro r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs hd hk hne
      rw [edges'] at hr1 hr2
      rcases List.mem_cons.mp hr1 with rfl | hr1 <;> rcases List.mem_cons.mp hr2 with rfl | hr2
      · rfl
      · have hne2 := freshE r2 hr2
        rw [ret_old r2.edge hne2] at hg2
        have hk' : (apply s ts (.createEdge a b k)).currentEdgeKind r2.edge = some k := by
          rw [← ck_new, ← hk]
        rw [ck_old r2.edge hne2] at hk'
        have ht : s.edgeTripleActive a b k = true := by
          simp [State.edgeTripleActive, List.any_eq_true]
          refine ⟨r2, hr2, ⟨⟨hb2, hs.symm⟩, hd.symm⟩, ?_⟩
          exact hk'
        exact absurd ht freshT
      · have hne1 := freshE r1 hr1
        rw [ret_old r1.edge hne1] at hg1
        have hk' : s.currentEdgeKind r1.edge = some k := by
          rw [← ck_old r1.edge hne1, hk, ck_new]
        have ht : s.edgeTripleActive a b k = true := by
          simp [State.edgeTripleActive, List.any_eq_true]
          refine ⟨r1, hr1, ⟨⟨hb1, hs⟩, hd⟩, ?_⟩
          simpa using hk'
        exact absurd ht freshT
      · have hne1 := freshE r1 hr1
        have hne2 := freshE r2 hr2
        rw [ret_old r1.edge hne1] at hg1
        rw [ret_old r2.edge hne2] at hg2
        have hk' : s.currentEdgeKind r1.edge = s.currentEdgeKind r2.edge := by
          rw [← ck_old r1.edge hne1, hk, ck_old r2.edge hne2]
        have hne' : s.currentEdgeKind r1.edge ≠ none := by
          rw [← ck_old r1.edge hne1]; exact hne
        exact h.uniqueActiveEdge r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs hd hk' hne'
  | labelEdge e k a b active ends open_ src dst freshT =>
    obtain ⟨p, hp, he, ha, hb'⟩ := edgeEndpoints_some ends
    have edges' : (apply s ts (.labelEdge e k)).edges =
        ⟨s.lastId + 1, e, a, b, .linked k⟩ :: s.edges := by simp [apply, applyEdges, ends]
    have birth_old (r : EdgeRow KindName) (hr : r ∈ (apply s ts (.labelEdge e k)).edges)
        (hb : r.eventId = r.edge) : r ∈ s.edges := by
      rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have hid : s.lastId + 1 = e := hb
        have bound : p.edge.toNat ≤ s.lastId.toNat := (edge_id_bound s h p hp).2
        rw [he, ← hid, next] at bound
        omega
      · exact hr
    have ret_same (x : EdgeId) : (apply s ts (.labelEdge e k)).edgeRetired x = s.edgeRetired x := by
      simp [State.edgeRetired, edges', EdgeEntry.isRetired]
    have ck_e : (apply s ts (.labelEdge e k)).currentEdgeKind e = some k := by
      have : (apply s ts (.labelEdge e k)).edgeRetired e = false := by
        rw [ret_same]; exact (not_iff_false (edgeRetired_iff _ _)).mpr open_
      simp [State.currentEdgeKind, edges', this]
    have ck_other (x : EdgeId) (hx : x ≠ e) :
        (apply s ts (.labelEdge e k)).currentEdgeKind x = s.currentEdgeKind x := by
      have hf : (apply s ts (.labelEdge e k)).edges.find? (fun r => r.edge == x) =
          s.edges.find? (fun r => r.edge == x) := by
        simp [edges', List.find?_cons, hx.symm]
      simp [State.currentEdgeKind, hf, ret_same]
    have ends_of_birth (r : EdgeRow KindName) (hr : r ∈ s.edges) (heq : r.edge = e) :
        r.src = a ∧ r.dst = b := by
      have := edge_ends_of_same s h hr hp (heq.trans he.symm)
      exact ⟨this.1.trans ha, this.2.trans hb'⟩
    refine ⟨started, dense, ordered, bounded, kI, nI, nkI, ?_, cI, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, h.nodeKindsListed, ?_, h.nodeLife, h.nodeBorn,
      h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted, ?_, ?_, ?_, ?_, h.claimLife,
      h.claimBorn, h.claimNamed, h.claimNodes, older⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact eI r hr
    · intro r hr k' he'; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · cases he'; exact active.1
      · exact h.edgeKinds r hr k' he'
    · rw [edges']; refine List.pairwise_cons.mpr ⟨?_, h.edgeLife⟩
      intro r hr hn
      have hn : e = r.edge := hn
      refine ⟨fun hx => open_ ⟨r, hr, hn.symm, hx⟩, ?_⟩
      show a = r.src ∧ b = r.dst
      rw [← ha, ← hb']
      rcases pairwise_split h.edgeLife hp hr with q | q | q
      · subst q; exact ⟨rfl, rfl⟩
      · exact (q (he.trans hn)).2
      · exact ⟨(q (he.trans hn).symm).2.1.symm, (q (he.trans hn).symm).2.2.symm⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · obtain ⟨q, hq, h2, h3⟩ := h.edgeBorn p hp
        exact ⟨q, by rw [edges']; exact List.mem_cons_of_mem _ hq, h2.trans he, h3⟩
      · obtain ⟨q, hq, h2⟩ := h.edgeBorn r hr
        exact ⟨q, by rw [edges']; exact List.mem_cons_of_mem _ hq, h2⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have := h.edgeEnds p hp; rw [ha, hb'] at this; exact this
      · exact h.edgeEnds r hr
    · intro r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs' hd' hk hne
      have hr1s := birth_old r1 hr1 hb1
      have hr2s := birth_old r2 hr2 hb2
      rw [ret_same] at hg1 hg2
      by_cases e1 : r1.edge = e
      · by_cases e2 : r2.edge = e
        · exact e1.trans e2.symm
        · have hk' : s.currentEdgeKind r2.edge = some k := by
            rw [← ck_other r2.edge e2, ← hk, e1, ck_e]
          have ends1 := ends_of_birth r1 hr1s e1
          have ht : s.edgeTripleActive a b k = true := by
            simp [State.edgeTripleActive, List.any_eq_true]
            refine ⟨r2, hr2s, ⟨⟨hb2, hs'.symm.trans ends1.1⟩, hd'.symm.trans ends1.2⟩, hk'⟩
          exact absurd ht freshT
      · by_cases e2 : r2.edge = e
        · have hk' : s.currentEdgeKind r1.edge = some k := by
            rw [← ck_other r1.edge e1, hk, e2, ck_e]
          have ends2 := ends_of_birth r2 hr2s e2
          have ht : s.edgeTripleActive a b k = true := by
            simp [State.edgeTripleActive, List.any_eq_true]
            refine ⟨r1, hr1s, ⟨⟨hb1, hs'.trans ends2.1⟩, hd'.trans ends2.2⟩, hk'⟩
          exact absurd ht freshT
        · have hk' : s.currentEdgeKind r1.edge = s.currentEdgeKind r2.edge := by
            rw [← ck_other r1.edge e1, hk, ck_other r2.edge e2]
          have hne' : s.currentEdgeKind r1.edge ≠ none := by
            rw [← ck_other r1.edge e1]; exact hne
          exact h.uniqueActiveEdge r1 hr1s r2 hr2s hb1 hb2 hg1 hg2 hs' hd' hk' hne'
  | retireEdge e listed open_ =>
    obtain ⟨a, b, ends⟩ := edgeEndpoints_of_listed listed
    obtain ⟨p, hp, he, ha, hb'⟩ := edgeEndpoints_some ends
    have edges' : (apply s ts (.retireEdge e)).edges =
        ⟨s.lastId + 1, e, a, b, .retired⟩ :: s.edges := by simp [apply, applyEdges, ends]
    have birth_old (r : EdgeRow KindName) (hr : r ∈ (apply s ts (.retireEdge e)).edges)
        (hb : r.eventId = r.edge) : r ∈ s.edges := by
      rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have hid : s.lastId + 1 = e := hb
        have bound : p.edge.toNat ≤ s.lastId.toNat := (edge_id_bound s h p hp).2
        rw [he, ← hid, next] at bound
        omega
      · exact hr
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
    have ck_other (x : EdgeId) (hx : x ≠ e) :
        (apply s ts (.retireEdge e)).currentEdgeKind x = s.currentEdgeKind x := by
      have hf : (apply s ts (.retireEdge e)).edges.find? (fun r => r.edge == x) =
          s.edges.find? (fun r => r.edge == x) := by
        simp [edges', List.find?_cons, hx.symm]
      simp [State.currentEdgeKind, hf, ret_other x hx]
    refine ⟨started, dense, ordered, bounded, kI, nI, nkI, ?_, cI, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, h.nodeKindsListed, ?_, h.nodeLife, h.nodeBorn,
      h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted, ?_, ?_, ?_, ?_, h.claimLife,
      h.claimBorn, h.claimNamed, h.claimNodes, older⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact eI r hr
    · intro r hr k' he'; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · cases he'
      · exact h.edgeKinds r hr k' he'
    · rw [edges']; refine List.pairwise_cons.mpr ⟨?_, h.edgeLife⟩
      intro r hr hn
      have hn : e = r.edge := hn
      refine ⟨fun hx => open_ ⟨r, hr, hn.symm, hx⟩, ?_⟩
      show a = r.src ∧ b = r.dst
      rw [← ha, ← hb']
      rcases pairwise_split h.edgeLife hp hr with q | q | q
      · subst q; exact ⟨rfl, rfl⟩
      · exact (q (he.trans hn)).2
      · exact ⟨(q (he.trans hn).symm).2.1.symm, (q (he.trans hn).symm).2.2.symm⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · obtain ⟨q, hq, h2, h3⟩ := h.edgeBorn p hp
        exact ⟨q, by rw [edges']; exact List.mem_cons_of_mem _ hq, h2.trans he, h3⟩
      · obtain ⟨q, hq, h2⟩ := h.edgeBorn r hr
        exact ⟨q, by rw [edges']; exact List.mem_cons_of_mem _ hq, h2⟩
    · intro r hr; rw [edges'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · have := h.edgeEnds p hp; rw [ha, hb'] at this; exact this
      · exact h.edgeEnds r hr
    · intro r1 hr1 r2 hr2 hb1 hb2 hg1 hg2 hs' hd' hk hne
      have hr1s := birth_old r1 hr1 hb1
      have hr2s := birth_old r2 hr2 hb2
      have ne1 : r1.edge ≠ e := by intro eq; rw [eq, ret_e] at hg1; cases hg1
      have ne2 : r2.edge ≠ e := by intro eq; rw [eq, ret_e] at hg2; cases hg2
      rw [ret_other r1.edge ne1] at hg1
      rw [ret_other r2.edge ne2] at hg2
      have hk' : s.currentEdgeKind r1.edge = s.currentEdgeKind r2.edge := by
        rw [← ck_other r1.edge ne1, hk, ck_other r2.edge ne2]
      have hne' : s.currentEdgeKind r1.edge ≠ none := by
        rw [← ck_other r1.edge ne1]; exact hne
      exact h.uniqueActiveEdge r1 hr1s r2 hr2s hb1 hb2 hg1 hg2 hs' hd' hk' hne'
  | acquireClaim n h' x live future free =>
    have claims' : (apply s ts (.acquireClaim n h' x)).claims =
        ⟨s.lastId + 1, s.lastId + 1, n, h', .leased, x⟩ :: s.claims := by simp [apply, applyClaims]
    refine ⟨started, dense, ordered, bounded, kI, nI, nkI, eI, ?_, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, h.nodeKindsListed, h.edgeKinds, h.nodeLife, h.nodeBorn,
      h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted, h.edgeLife, h.edgeBorn, h.edgeEnds,
      h.uniqueActiveEdge, ?_, ?_, ?_, ?_, ?_⟩
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact cI r hr
    · rw [claims']; refine List.pairwise_cons.mpr ⟨?_, h.claimLife⟩
      intro r hr hn
      exact absurd ⟨r, hr, hn.symm⟩ freshClaim
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨_, by rw [claims']; simp, rfl, rfl⟩
      · obtain ⟨b, hb, h2⟩ := h.claimBorn r hr
        exact ⟨b, by rw [claims']; exact List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr hs; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact rfl
      · exact h.claimNamed r hr hs
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact live.1
      · exact h.claimNodes r hr
    · rw [claims']; refine List.pairwise_cons.mpr ⟨?_, ?_⟩
      · intro r hr _ hs hn
        by_cases hg : ClaimGone s r.claim
        · exact .inl (by
            obtain ⟨q, hq, hqc, hqs⟩ := hg
            exact ⟨q, List.mem_cons_of_mem _ hq, hqc, hqs⟩)
        · refine .inr (Int.not_lt.mp fun hlt => ?_)
          exact free r ⟨hr, hs, hg, hlt⟩ hn.symm
      · exact older.imp fun hh p q r => (hh p q r).imp (fun g => by
          obtain ⟨w, hw, hwc, hws⟩ := g
          exact ⟨w, List.mem_cons_of_mem _ hw, hwc, hws⟩) id
  | retireClaim c old lease open_ =>
    obtain ⟨hm, hc, hs⟩ := leaseOf_some lease
    have claims' : (apply s ts (.retireClaim c)).claims =
        retiredRow (s.lastId + 1) old :: s.claims := by simp [apply, applyClaims, lease]
    refine ⟨started, dense, ordered, bounded, kI, nI, nkI, eI, ?_, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, h.nodeKindsListed, h.edgeKinds, h.nodeLife, h.nodeBorn,
      h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted, h.edgeLife, h.edgeBorn, h.edgeEnds,
      h.uniqueActiveEdge, ?_, ?_, ?_, ?_, ?_⟩
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · exact cI r hr
    · rw [claims']; refine List.pairwise_cons.mpr ⟨?_, h.claimLife⟩
      intro r hr hn
      have hn : old.claim = r.claim := hn
      have hr' := mem_after_retire open_ hr (hn.symm.trans hc)
      refine ⟨hr', ?_⟩
      rcases pairwise_split h.claimLife hm hr with rfl | h1 | h1
      · rfl
      · have := (h1 hn).2; rw [this] at hs; simp [retiredRow] at hs
      · have := (h1 hn.symm).2; rw [this] at hr'; simp [retiredRow] at hr'
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨old, by rw [claims']; exact List.mem_cons_of_mem _ hm, rfl, hs⟩
      · obtain ⟨b, hb, h2⟩ := h.claimBorn r hr
        exact ⟨b, by rw [claims']; exact List.mem_cons_of_mem _ hb, h2⟩
    · intro r hr hs'; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · simp [retiredRow] at hs'
      · exact h.claimNamed r hr hs'
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact h.claimNodes old hm
      · exact h.claimNodes r hr
    · rw [claims']; refine List.pairwise_cons.mpr ⟨?_, ?_⟩
      · intro r hr hs' _ _; simp [retiredRow] at hs'
      · exact older.imp fun hh p q r => (hh p q r).imp (fun g => by
          obtain ⟨w, hw, hwc, hws⟩ := g
          exact ⟨w, by rw [claims']; exact List.mem_cons_of_mem _ hw, hwc, hws⟩) id
  | transferClaim o h' x old lease open_ node current future =>
    obtain ⟨hm, hc, hs⟩ := leaseOf_some lease
    have claims' : (apply s ts (.transferClaim o h' x)).claims =
        ⟨s.lastId + 1, s.lastId + 1, old.node, h', .leased, x⟩ ::
          retiredRow (s.lastId + 1) old :: s.claims := by simp [apply, applyClaims, lease]
    refine ⟨started, dense, ordered, bounded, kI, nI, nkI, eI, ?_, h.noEmptyKind, h.noEmptyKey,
      h.uniqueKey, h.kindLife, h.kindBorn, h.nodeKindsListed, h.edgeKinds, h.nodeLife, h.nodeBorn,
      h.nodeKindNodes, h.nodeRowsSorted, h.nodeKindRowsSorted, h.edgeLife, h.edgeBorn, h.edgeEnds,
      h.uniqueActiveEdge, ?_, ?_, ?_, ?_, ?_⟩
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact new
      · rcases List.mem_cons.mp hr with rfl | hr
        · exact new
        · exact cI r hr
    · rw [claims']; refine List.pairwise_cons.mpr ⟨?_, List.pairwise_cons.mpr ⟨?_, h.claimLife⟩⟩
      · intro r hr hn
        exfalso
        rcases List.mem_cons.mp hr with rfl | hr
        · exact freshClaim ⟨old, hm, hn.symm⟩
        · exact freshClaim ⟨r, hr, hn.symm⟩
      · intro r hr hn
        have hn : old.claim = r.claim := hn
        have hr' := mem_after_retire open_ hr (hn.symm.trans hc)
        refine ⟨hr', ?_⟩
        rcases pairwise_split h.claimLife hm hr with rfl | h1 | h1
        · rfl
        · have := (h1 hn).2; rw [this] at hs; simp [retiredRow] at hs
        · have := (h1 hn.symm).2; rw [this] at hr'; simp [retiredRow] at hr'
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact ⟨_, by rw [claims']; simp, rfl, rfl⟩
      · rcases List.mem_cons.mp hr with rfl | hr
        · exact ⟨old, by rw [claims']; exact List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hm), rfl, hs⟩
        · obtain ⟨b, hb, h2⟩ := h.claimBorn r hr
          exact ⟨b, by rw [claims']; exact List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hb), h2⟩
    · intro r hr hs'; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact rfl
      · rcases List.mem_cons.mp hr with rfl | hr
        · simp [retiredRow] at hs'
        · exact h.claimNamed r hr hs'
    · intro r hr; rw [claims'] at hr
      rcases List.mem_cons.mp hr with rfl | hr
      · exact h.claimNodes old hm
      · rcases List.mem_cons.mp hr with rfl | hr
        · exact h.claimNodes old hm
        · exact h.claimNodes r hr
    · rw [claims']; refine List.pairwise_cons.mpr ⟨?_, List.pairwise_cons.mpr ⟨?_, ?_⟩⟩
      · intro r hr _ hs2 hn
        rcases List.mem_cons.mp hr with rfl | hr
        · simp [retiredRow] at hs2
        · have hn : old.node = r.node := hn
          have gone : r = old → ClaimGone (apply s ts (.transferClaim o h' x)) r.claim := by
            intro e; subst e
            exact ⟨retiredRow (s.lastId + 1) r, by rw [claims']; simp, rfl, rfl⟩
          rcases pairwise_split older hm hr with e | h1 | h1
          · exact .inl (gone e.symm)
          · exact (h1 hs hs2 hn).imp (fun g => by
              obtain ⟨w, hw, hwc, hws⟩ := g
              exact ⟨w, by rw [claims']; exact List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hw), hwc, hws⟩) id
          · rcases h1 hs2 hs hn.symm with h2 | h2
            · exact absurd (hc ▸ h2) open_
            · exact absurd h2 (Int.not_le.mpr current)
      · intro r hr hs' _ _; simp [retiredRow] at hs'
      · exact older.imp fun hh p q r => (hh p q r).imp (fun g => by
          obtain ⟨w, hw, hwc, hws⟩ := g
          exact ⟨w, by rw [claims']; exact List.mem_cons_of_mem _ (List.mem_cons_of_mem _ hw), hwc, hws⟩) id

theorem step_inv (s s' : State KindName) (ts : Timestamp) (op : Op KindName)
    (h : Inv s) (hs : step s ts op = .ok s') : Inv s' := by
  obtain ⟨hv, rfl⟩ := (step_ok_iff s s' ts op).mp hs
  exact apply_inv s ts op h hv

theorem reachable_inv (s : State KindName) (h : Reachable s) : Inv s := by
  induction h with
  | genesis t0 => exact genesis_inv t0
  | step s s' ts op _ hs ih => exact step_inv s s' ts op ih hs

def activeKinds (s : State KindName) : List KindName :=
  ((s.kinds.filter fun r => r.action == .add && !kindRetired s.kinds r.kind).map (·.kind)).reverse

def kindListing (s : State KindName) : List KindName := activeKinds s

def vocabVersion (s : State KindName) : Nat := s.kinds.length

theorem activeKinds_iff (s : State KindName) (h : Inv s) (k : KindName) :
    k ∈ activeKinds s ↔ KindActive s.kinds k := by
  have gone := not_iff_false (kindRetired_iff s.kinds k)
  simp only [activeKinds, List.mem_reverse, List.mem_map, List.mem_filter, Bool.and_eq_true,
    beq_iff_eq, Bool.not_eq_true', KindActive]
  constructor
  · rintro ⟨r, ⟨h1, h2, h3⟩, rfl⟩
    exact ⟨⟨r, h1, rfl⟩, (not_iff_false (kindRetired_iff _ _)).mp h3⟩
  · rintro ⟨⟨r, h1, rfl⟩, h3⟩
    obtain ⟨b, hb, hk, ha⟩ := h.kindBorn r h1
    exact ⟨b, ⟨hb, ha, by rw [hk]; exact gone.mpr h3⟩, hk⟩

theorem any_fresh_kind_accepted (s : State KindName) (ts : Timestamp) (k : KindName)
    (fits : opSize (.addKind k) ≤ maxPayload) (idFree : s.lastId.toNat < maxEventId)
    (clock : s.lastTime ≤ ts) (ok : validKind k = true) (fresh : ¬ KindListed s.kinds k) :
    step s ts (.addKind k) = .ok (apply s ts (.addKind k)) :=
  (step_ok_iff _ _ _ _).mpr ⟨⟨fits, idFree, clock, .addKind k ok fresh⟩, rfl⟩

end RevisedAlgebra
