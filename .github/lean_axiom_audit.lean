import Lean
import Lean.Util.CollectAxioms
import Frame
import R1Rules
import R2Facts
import R3Codec
import R4Replay
import R7Header
import R5Store
import Observers
import R8Trace

open Lean

def specModules : List Name :=
  [`Frame, `R1Rules, `R2Facts, `R3Codec, `R4Replay, `R7Header, `R5Store, `Observers, `R8Trace]

def allowedAxioms : List Name :=
  [`propext, `Classical.choice, `Quot.sound]

def moduleOf (env : Environment) (n : Name) : Option Name :=
  match env.getModuleIdxFor? n with
  | some idx => env.header.moduleNames[idx]?
  | none => none

run_meta do
  let env ← getEnv
  for moduleName in specModules do
    unless env.header.moduleNames.contains moduleName do
      throwError "missing compiled module {moduleName}"
  let mut specCount : Nat := 0
  let mut declared : Array Name := #[]
  let mut hits : Array String := #[]
  let names := env.constants.fold (init := (#[] : Array Name)) fun acc n _ => acc.push n
  for n in names do
    match moduleOf env n with
    | some moduleName =>
      if specModules.contains moduleName then
        specCount := specCount + 1
        match env.find? n with
        | some (.axiomInfo _) => declared := declared.push n
        | _ => pure ()
        let axs ← collectAxioms n
        for ax in axs do
          unless allowedAxioms.contains ax do
            hits := hits.push s!"{n} depends on {ax}"
    | none => pure ()
  if specCount == 0 then
    throwError "axiom audit found no spec constants"
  if declared.size > 0 then
    throwError "declared axioms in spec modules: {declared}"
  if hits.size > 0 then
    throwError "nonstandard axioms in spec modules: {hits}"

#print axioms RevisedAlgebra.entityType_node_live_iff
#print axioms RevisedAlgebra.entityType_retired_node_live_iff
#print axioms RevisedAlgebra.entityType_edge_live_iff
#print axioms RevisedAlgebra.entityType_retired_edge_live_iff
#print axioms RevisedAlgebra.entityType_claim_live_iff
#print axioms RevisedAlgebra.entityType_retired_claim_live_iff
#print axioms RevisedAlgebra.asOf_key_history_unique
#print axioms RevisedAlgebra.retired_key_non_resurrection
#print axioms RevisedAlgebra.readyFiltered_empty_dependsOn_sub
#print axioms RevisedAlgebra.activeClaims_retired_node
#print axioms RevisedAlgebra.readyFiltered_excludes_doneKinds
#print axioms RevisedStore.beginWrite_refused_of_poison
#print axioms RevisedStore.beginWrite_refused_of_halt
#print axioms RevisedStore.commit_clean
#print axioms RevisedStore.synced_survives_crash
#print axioms RevisedStore.synced_commit_durable
#print axioms RevisedStore.crash_image
#print axioms RevisedStore.torn_kept_ne
#print axioms RevisedStore.crash_reopen_sound
#print axioms RevisedStore.recover_crash_idempotent
#print axioms RevisedStore.poison_prevents_midlog_corruption
#print axioms RevisedStore.midlog_corrupt_untouched
#print axioms RevisedStore.halted_refuses_write
#print axioms RevisedStore.shared_torn_refuses
#print axioms RevisedStore.rw_lock_mutual_exclusion
#print axioms RevisedStore.write_requires_exclusive
#print axioms RevisedStore.shared_reader_read_only
#print axioms RevisedStore.committed_prefix_stable
#print axioms RevisedStore.lock_serial_commit
#print axioms RevisedStore.multi_writer_linearizable
#print axioms RevisedStore.openRead_never_changes_disk
#print axioms RevisedStore.open_never_creates_absent
#print axioms RevisedStore.open_never_creates_headerOnly
#print axioms RevisedStore.create_from_absent_or_lockOnly
#print axioms RevisedStore.create_from_headerOnly
#print axioms RevisedStore.create_on_complete_matches_openWrite
#print axioms RevisedStore.complete_torn_recovery
#print axioms RevisedStore.openWrite_repairs_empty_iff_unchanged
#print axioms RevisedStore.create_silent_iff_unchanged
