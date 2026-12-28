import ResumeVerify
open ResumeVerify
-- Regression: an empty result must not certify a nonempty document.
example : check emptyInput = false := by decide +kernel
-- Regression: visible overhang is checked independently of logical advance.
example : ¬ inside ⟨0,0,100,100⟩ ⟨0,0,101,99⟩ := by decide +kernel
-- Repeated glyphs in one cluster are legal; broken source ranges are not.
example : clusterChain [⟨1,0,2,0,0,none⟩, ⟨2,0,2,0,0,none⟩, ⟨3,2,3,0,0,none⟩] := by decide +kernel
example : ¬ clusterChain [⟨1,0,2,0,0,none⟩, ⟨2,1,3,0,0,none⟩] := by decide +kernel

private def groupedBlock (id : String) (page : Nat) (group : String) : Block :=
  ⟨⟨id,4,[],[],[],[],1,2,false,false,0,group⟩,id,page,⟨0,0,0,0⟩,[],[],[],[],[]⟩
example : pageGroupsValid [groupedBlock "a" 0 "job", groupedBlock "b" 0 "job"] := by decide +kernel
-- False keepNext flags cannot authorize a page break inside a description.
example : ¬ pageGroupsValid [groupedBlock "a" 0 "job", groupedBlock "b" 1 "job"] := by decide +kernel
example : pageGroupsValid [groupedBlock "a" 0 "", groupedBlock "b" 1 ""] := by decide +kernel
example : ¬ pageGroupsValid [groupedBlock "a" 0 "job", groupedBlock "b" 0 "other",
    groupedBlock "c" 0 "job"] := by decide +kernel

-- Standard half-inch (36 pt = 147456 grid units) minimum page margins.
example : profileValid {} := by decide +kernel
example : ¬ profileValid { margin := 147455 } := by decide +kernel
example : ¬ profileValid { margin := 65536 } := by decide +kernel
example : ¬ profileValid { verticalMargin := 147455 } := by decide +kernel
example : ¬ profileValid { verticalMargin := 65536 } := by decide +kernel
example (p : Profile) (h : profileValid p) : minMargin ≤ p.margin :=
  (profileValid_minMargin p h).1
example (p : Profile) (h : profileValid p) : minMargin ≤ p.verticalMargin :=
  (profileValid_minMargin p h).2
example : minMargin = 147456 := minMargin_matches_schema_bound
