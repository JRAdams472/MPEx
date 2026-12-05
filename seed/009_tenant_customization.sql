-- MPE-381 phase 7: synthetic tenant/investor customization overlays.
--
-- MPEx has no first-class tenant/investor primitive. These rows demonstrate
-- tenant customization as layered program/matrix content over the seeded
-- agency catalog. They are deliberately manual-attachment programs: callers
-- opt in with scenario.programs because there is no canonical tenant fact and
-- no tenant-resolution service. All content is PII-free, idempotent draft
-- content, and does not overwrite agency base decisions.
--
-- Reason provenance is pipeline-generated as source 'program:<programKey>'.
-- Artifact metadata records that these are synthetic examples, not agency or
-- confidential investor rules.

INSERT INTO programs (key,status,spec) VALUES
('tenantAlphaStrictCredit','draft',$p${
  "code": "tenantAlphaStrictCredit",
  "name": "Tenant Alpha Strict Credit Overlay",
  "kind": "program",
  "appliesTo": {
    "loanTypes": ["conventional"],
    "amortization": ["fixed"],
    "agencies": ["fnma"]
  },
  "attachment": {"mode": "manual"},
  "eligibility": {
    "additionalRules": [
      {
        "when": "borrower.creditScore < 700",
        "reasonId": "tenant.fico.min",
        "message": "Tenant Alpha requires creditScore >= 700"
      }
    ]
  },
  "metadata": {
    "layer": "tenant-overlay",
    "tenantOverlayCode": "tenantAlpha",
    "synthetic": true,
    "reasonSource": "program:tenantAlphaStrictCredit",
    "source": {
      "type": "tenant-customization-demonstration",
      "document": "MPEx synthetic tenant overlay catalog",
      "note": "executable tenant preference layered over the FNMA baseline; not agency guidance"
    },
    "processOnly": [
      "tenant selection is not a platform primitive; callers request this overlay explicitly in scenario.programs"
    ]
  }
}$p$),
('tenantAlphaStatePropertyExclusion','draft',$p${
  "code": "tenantAlphaStatePropertyExclusion",
  "name": "Tenant Alpha State and Property Exclusion Overlay",
  "kind": "program",
  "appliesTo": {
    "loanTypes": ["conventional"],
    "amortization": ["fixed"],
    "agencies": ["fnma"]
  },
  "attachment": {"mode": "manual"},
  "eligibility": {
    "additionalRules": [
      {
        "when": "property.state == 'FL'",
        "reasonId": "tenant.state.excluded",
        "message": "Tenant Alpha does not purchase properties in FL"
      },
      {
        "when": "property.type == 'condo'",
        "reasonId": "tenant.property.type.excluded",
        "message": "Tenant Alpha does not purchase condo properties"
      }
    ]
  },
  "metadata": {
    "layer": "tenant-overlay",
    "tenantOverlayCode": "tenantAlpha",
    "synthetic": true,
    "reasonSource": "program:tenantAlphaStatePropertyExclusion",
    "source": {
      "type": "tenant-customization-demonstration",
      "document": "MPEx synthetic tenant overlay catalog",
      "note": "executable state/property exclusions layered over the FNMA baseline; not agency guidance"
    },
    "processOnly": [
      "tenant selection is not a platform primitive; callers request this overlay explicitly in scenario.programs"
    ]
  }
}$p$),
('tenantAlphaPricingOverlay','draft',$p${
  "code": "tenantAlphaPricingOverlay",
  "name": "Tenant Alpha Pricing Overlay",
  "kind": "program",
  "appliesTo": {
    "loanTypes": ["conventional"],
    "amortization": ["fixed"],
    "agencies": ["fnma"]
  },
  "attachment": {"mode": "manual"},
  "pricing": {
    "matrices": ["llpa.tenantAlpha.priceOverlay"]
  },
  "metadata": {
    "layer": "tenant-overlay",
    "tenantOverlayCode": "tenantAlpha",
    "synthetic": true,
    "reasonSource": "program:tenantAlphaPricingOverlay",
    "source": {
      "type": "tenant-customization-demonstration",
      "document": "MPEx synthetic tenant overlay catalog",
      "note": "executable pricing adjustment layered over the FNMA baseline; not agency guidance or confidential investor pricing"
    },
    "processOnly": [
      "tenant selection is not a platform primitive; callers request this overlay explicitly in scenario.programs"
    ]
  }
}$p$),
('tenantAlphaHomeReadyTightening','draft',$p${
  "code": "tenantAlphaHomeReadyTightening",
  "name": "Tenant Alpha HomeReady Tightening Overlay",
  "kind": "program",
  "appliesTo": {
    "loanTypes": ["conventional"],
    "amortization": ["fixed"],
    "agencies": ["fnma"]
  },
  "attachment": {"mode": "manual"},
  "eligibility": {
    "additionalRules": [
      {
        "when": "loan.ltv > 95",
        "reasonId": "tenant.homeready.ltv.max",
        "message": "Tenant Alpha caps HomeReady-style loans at 95% LTV"
      }
    ]
  },
  "metadata": {
    "layer": "tenant-overlay",
    "tenantOverlayCode": "tenantAlpha",
    "synthetic": true,
    "reasonSource": "program:tenantAlphaHomeReadyTightening",
    "source": {
      "type": "tenant-customization-demonstration",
      "document": "MPEx synthetic tenant overlay catalog",
      "note": "executable tightening intended to be requested with homeReady; not agency guidance"
    },
    "processOnly": [
      "program specs cannot condition on another program being attached; callers layer this overlay with homeReady explicitly"
    ]
  }
}$p$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,updated_at=now();

-- One-cell pricing matrix in the canonical MatrixSpec/JDM shape. Because the
-- key is declared only by tenantAlphaPricingOverlay, normal pricing never
-- applies it; it activates only when that program is attached.
INSERT INTO matrices (key,kind,product_code,status,spec,jdm) VALUES
('llpa.tenantAlpha.priceOverlay','llpa',NULL,'draft',$spec${
  "rows": [{"id": "match", "expr": "true"}],
  "cols": [{"id": "all", "expr": "true"}],
  "cells": {"match:all": 0.375},
  "op": "sum",
  "priority": 65
}$spec$,$jdm${
  "nodes": [
    {"id": "in", "type": "inputNode", "name": "Request"},
    {"id": "mtx", "type": "decisionTableNode", "name": "Matrix", "content": {
      "hitPolicy": "first",
      "inputs": [{"id": "i1", "name": "cell", "field": ""}],
      "outputs": [{"id": "o1", "name": "adjustment", "field": "adjustments[]"}],
      "rules": [
        {"_id": "match:all", "i1": "(true) and (true)", "o1": "0.375"}
      ]
    }},
    {"id": "agg", "type": "expressionNode", "name": "Aggregate", "content": {"expressions": [
      {"id": "e1", "key": "adjustments", "value": "adjustments ?? []"},
      {"id": "e2", "key": "value", "value": "sum(adjustments ?? [])"},
      {"id": "e3", "key": "op", "value": "'sum'"}
    ]}},
    {"id": "out", "type": "outputNode", "name": "Response"}
  ],
  "edges": [
    {"id": "e1", "sourceId": "in", "targetId": "mtx"},
    {"id": "e2", "sourceId": "mtx", "targetId": "agg"},
    {"id": "e3", "sourceId": "agg", "targetId": "out"}
  ]
}$jdm$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,jdm=EXCLUDED.jdm,updated_at=now();
