import ResumeVerify.Geometry
namespace ResumeVerify
def lineSourceValid (body : Source) (l : Line) : Prop :=
  l.first < l.last ∧ l.last ≤ body.length ∧
  sources l.runs = (body.drop l.first).take (l.last-l.first)
instance (s : Source) (l : Line) : Decidable (lineSourceValid s l) := by unfold lineSourceValid; infer_instance

def coverage (b : Block) : Prop :=
  b.spec.body ≠ [] ∧ b.lines ≠ [] ∧
  (b.lines.head?).map Line.first = some 0 ∧
  (b.lines.getLast?).map Line.last = some b.spec.body.length ∧
  (∀ l ∈ b.lines, lineSourceValid b.spec.body l) ∧
  (∀ pair ∈ b.lines.zip b.lines.tail,
    pair.2.first = pair.1.last+1 ∧ (b.spec.body[pair.1.last]?).map Prod.fst = some 32) ∧
  (∀ pos ∈ b.spec.required, ∃ l ∈ b.lines, l.last = pos ∧ pos < b.spec.body.length) ∧
  sources b.labelRuns = b.spec.label ∧ sources b.right = b.spec.right
instance (b : Block) : Decidable (coverage b) := by unfold coverage; infer_instance
end ResumeVerify
