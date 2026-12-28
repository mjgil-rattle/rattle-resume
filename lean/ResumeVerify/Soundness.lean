import ResumeVerify.Check
namespace ResumeVerify
-- This proposition states geometry/coverage relations; it is not an alias for checker acceptance.
def ValidLayout (d : Input) : Prop :=
  profileValid d.profile ∧ 0 < d.pages ∧ d.pages ≤ d.profile.maxPages ∧ sequenceValid d ∧
  (∀ b ∈ d.blocks, blockValid d.profile (!d.headerSpecs.isEmpty) d.pages b) ∧
  (∀ h ∈ d.header, headerValid d.profile d.pages d.headerSpecs h)
theorem check_sound (d : Input) (h : check d = true) : ValidLayout d := by
  simp only [check, Bool.and_eq_true, List.all_eq_true, checkBlock, checkHeader, decide_eq_true_eq] at h
  rcases h with ⟨⟨outer, blocks⟩, heads⟩
  have outer' : profileValid d.profile ∧ 0 < d.pages ∧ d.pages ≤ d.profile.maxPages ∧ sequenceValid d := by
    exact of_decide_eq_true outer
  exact ⟨outer'.1, outer'.2.1, outer'.2.2.1, outer'.2.2.2, blocks, heads⟩
#print axioms check_sound

theorem grouped_blocks_same_page (d : Input) (h : ValidLayout d)
    (a b : Block) (ha : a ∈ d.blocks) (hb : b ∈ d.blocks)
    (named : a.spec.pageGroup ≠ "")
    (same : a.spec.pageGroup = b.spec.pageGroup) : a.page = b.page := by
  exact h.2.2.2.1.1.2 a ha b hb named same
#print axioms grouped_blocks_same_page
end ResumeVerify
