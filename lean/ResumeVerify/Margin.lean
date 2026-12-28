import ResumeVerify.Soundness
namespace ResumeVerify

/-- The schema stores margins in 1/4096-pt grid units; 0.5 in = 36 pt. -/
def minimumMarginSchemaBound : Int := 147456

theorem minMargin_matches_schema_bound :
    minMargin = minimumMarginSchemaBound := by
  rfl

/-- Every profile accepted by `profileValid` satisfies the 0.5-inch margin rule
on all four sides, matching Rust `Profile::validate` and both JSON schemas. -/
theorem profileValid_minMargin (p : Profile) (h : profileValid p) :
    minMargin ≤ p.margin ∧ minMargin ≤ p.verticalMargin := by
  simp only [profileValid] at h
  omega

theorem checkedProfile_satisfies_minMargin (p : Profile) (h : decide (profileValid p) = true) :
    minMargin ≤ p.margin ∧ minMargin ≤ p.verticalMargin :=
  profileValid_minMargin p (of_decide_eq_true h)

theorem check_margin_lower_bound (d : Input) (h : check d = true) :
    minMargin ≤ d.profile.margin ∧ minMargin ≤ d.profile.verticalMargin := by
  have valid := check_sound d h
  exact profileValid_minMargin d.profile valid.1

end ResumeVerify
