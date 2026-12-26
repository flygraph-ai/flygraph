import Lean
import Lean.Util.CollectAxioms
import Frame
import R1Rules
import R2Facts
import R3Codec
import R4Replay
import R7Header
import Observers
import R8Trace

open Lean

def specModules : List Name :=
  [`Frame, `R1Rules, `R2Facts, `R3Codec, `R4Replay, `R7Header, `Observers, `R8Trace]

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
