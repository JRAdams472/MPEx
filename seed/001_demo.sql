-- Demo seed: products + per-product eligibility decisions.
-- Runs via `RUN_SEED=1` on the api service after sqlx migrations (idempotent).

-- Per-row upsert idempotent: migration 0009 pre-inserts VA30 before seeding,
-- so inserts must converge existing rows rather than skip the whole catalog.
-- Rate-source columns mirror the migration's mapping: `mnd_label` = MND index base
-- product, `base_product_code`+`rate_adjustment` = derived (FHA15 demos
-- this), neither = manual sheet.
INSERT INTO products (code, name, loan_type, amortization, term_months, description,
                      mnd_label, base_product_code, rate_adjustment, eligibility_base, catalog_lane)
VALUES
  ('CONV30',  'Conventional 30-Year Fixed', 'conventional', 'fixed', 360, 'Conforming conventional fixed-rate, 30y', '30 Yr. Fixed', NULL, 0, 'eligibility.base.conventionalFixed', 'test'),
  ('CONV15',  'Conventional 15-Year Fixed', 'conventional', 'fixed', 180, 'Conforming conventional fixed-rate, 15y', '15 Yr. Fixed', NULL, 0, 'eligibility.base.conventionalFixed', 'test'),
  ('CONV75ARM','Conventional 7/6 ARM',      'conventional', 'arm',   360, 'Conforming conventional ARM, 7y fixed then 6mo adj', '7/6 SOFR ARM', NULL, 0, 'eligibility.base.conventionalArm', 'test'),
  ('FHA30',   'FHA 30-Year Fixed',          'fha',          'fixed', 360, 'FHA-insured fixed-rate, 30y', '30 Yr. FHA', NULL, 0, 'eligibility.base.fha', 'live'),
  ('JUMBO30', 'Jumbo 30-Year Fixed',        'jumbo',        'fixed', 360, 'Non-conforming jumbo fixed-rate, 30y', '30 Yr. Jumbo', NULL, 0, 'eligibility.base.jumbo', 'live'),
  ('VA30',    'VA 30-Year Fixed',           'va',           'fixed', 360, 'VA-guaranteed fixed-rate, 30y', '30 Yr. VA', NULL, 0, 'eligibility.base.va', 'live'),
  ('FHA15',   'FHA 15-Year Fixed',          'fha',          'fixed', 180, 'FHA-insured fixed-rate, 15y — derived off FHA30', NULL, 'FHA30', -0.25, 'eligibility.base.fha', 'live')
ON CONFLICT (code) DO UPDATE SET
  name = EXCLUDED.name,
  loan_type = EXCLUDED.loan_type,
  amortization = EXCLUDED.amortization,
  term_months = EXCLUDED.term_months,
  description = EXCLUDED.description,
  mnd_label = EXCLUDED.mnd_label,
  base_product_code = EXCLUDED.base_product_code,
  rate_adjustment = EXCLUDED.rate_adjustment,
  eligibility_base = EXCLUDED.eligibility_base,
  catalog_lane = EXCLUDED.catalog_lane;

-- Eligibility composition (MPE-343): shared base decisions
-- (eligibility.base.<group>) carry the group's fail conditions with
-- source 'base', including term-bucket rules keyed by the injected
-- product.termMonths anchor (MPE-346); product decisions are thin or
-- absent (CONV75ARM keeps its ARM fixed-period rule) with source 'product'.
-- The pipeline ANDs the verdicts and concatenates reasons base-first.
-- Graph shape per decision:
--   input -> decision table of fail conditions (first-hit, reasons[] collects ALL
--   matched reasons) -> expression node computes eligible = len(reasons ?? []) == 0
-- Output contract: { "eligible": bool, "reasons": [{id, message, source}] }
-- (MPE-341 structured reasons: source is base|product|program:<code>; ids are
-- stable rule identities shared across products for overlay suppression.)

INSERT INTO decisions (key, kind, product_code, status, jdm)
SELECT key, kind, product_code, status, jdm::jsonb FROM (VALUES
('eligibility.base.conventionalFixed', 'eligibility', NULL, 'draft', $$
{
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request",
      "position": {
        "x": 0,
        "y": 0
      }
    },
    {
      "id": "termBucket",
      "type": "expressionNode",
      "name": "Term bucket",
      "position": {
        "x": 140,
        "y": 110
      },
      "content": {
        "passThrough": true,
        "expressions": [
          {
            "id": "tb1",
            "key": "termInBucket",
            "value": "((product.termMonths == 360) and (loan.termMonths > 240) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths > 120) and (loan.termMonths <= 180))"
          }
        ]
      }
    },
    {
      "id": "tbl",
      "type": "decisionTableNode",
      "name": "Eligibility rules",
      "position": {
        "x": 280,
        "y": 0
      },
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "Loan type",
            "field": "loan.type"
          },
          {
            "id": "i2",
            "name": "LTV",
            "field": "loan.ltv"
          },
          {
            "id": "i3",
            "name": "FICO",
            "field": "borrower.creditScore"
          },
          {
            "id": "i4",
            "name": "Occupancy",
            "field": "property.occupancy"
          },
          {
            "id": "i5",
            "name": "Units",
            "field": "loan.units"
          },
          {
            "id": "i6",
            "name": "Amortization",
            "field": "loan.amortization"
          },
          {
            "id": "i7",
            "name": "Term in bucket",
            "field": "termInBucket"
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "reason",
            "field": "reasons[]"
          }
        ],
        "rules": [
          {
            "_id": "r1",
            "i1": "!= 'conventional'",
            "o1": "{id: 'loanType.mismatch', message: 'loan type must be conventional', source: 'base'}"
          },
          {
            "_id": "r2",
            "i2": "> 95",
            "o1": "{id: 'ltv.max', message: 'ltv exceeds 95%', source: 'base'}"
          },
          {
            "_id": "r3",
            "i3": "< 620",
            "o1": "{id: 'fico.min', message: 'creditScore below 620', source: 'base'}"
          },
          {
            "_id": "r5",
            "i5": "> 4",
            "o1": "{id: 'units.max', message: 'max 4 units', source: 'base'}"
          },
          {
            "_id": "r6",
            "i6": "'arm'",
            "o1": "{id: 'amortization.mismatch', message: 'fixed rate only', source: 'base'}"
          },
          {
            "_id": "termBucket",
            "i7": "false",
            "o1": "{id: 'term.bucket', message: 'term outside the product term bucket', source: 'base'}"
          }
        ]
      }
    },
    {
      "id": "fin",
      "type": "expressionNode",
      "name": "Verdict",
      "position": {
        "x": 560,
        "y": 0
      },
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "eligible",
            "value": "len(reasons ?? []) == 0"
          },
          {
            "id": "e2",
            "key": "reasons",
            "value": "reasons ?? []"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response",
      "position": {
        "x": 840,
        "y": 0
      }
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "termBucket"
    },
    {
      "id": "e1b",
      "sourceId": "termBucket",
      "targetId": "tbl"
    },
    {
      "id": "e2",
      "sourceId": "tbl",
      "targetId": "fin"
    },
    {
      "id": "e3",
      "sourceId": "fin",
      "targetId": "out"
    }
  ]
}
$$),
('eligibility.base.conventionalArm', 'eligibility', NULL, 'draft', $$
{
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request",
      "position": {
        "x": 0,
        "y": 0
      }
    },
    {
      "id": "tbl",
      "type": "decisionTableNode",
      "name": "Eligibility rules",
      "position": {
        "x": 280,
        "y": 0
      },
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "Loan type",
            "field": "loan.type"
          },
          {
            "id": "i2",
            "name": "LTV",
            "field": "loan.ltv"
          },
          {
            "id": "i3",
            "name": "FICO",
            "field": "borrower.creditScore"
          },
          {
            "id": "i4",
            "name": "Occupancy",
            "field": "property.occupancy"
          },
          {
            "id": "i5",
            "name": "Units",
            "field": "loan.units"
          },
          {
            "id": "i6",
            "name": "Amortization",
            "field": "loan.amortization"
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "reason",
            "field": "reasons[]"
          }
        ],
        "rules": [
          {
            "_id": "r1",
            "i1": "!= 'conventional'",
            "o1": "{id: 'loanType.mismatch', message: 'loan type must be conventional', source: 'base'}"
          },
          {
            "_id": "r2",
            "i2": "> 95",
            "o1": "{id: 'ltv.max', message: 'ltv exceeds 95% for ARM', source: 'base'}"
          },
          {
            "_id": "r3",
            "i3": "< 620",
            "o1": "{id: 'fico.min', message: 'creditScore below 620', source: 'base'}"
          },
          {
            "_id": "r5",
            "i5": "> 4",
            "o1": "{id: 'units.max', message: 'max 4 units', source: 'base'}"
          },
          {
            "_id": "r6",
            "i6": "'fixed'",
            "o1": "{id: 'amortization.mismatch', message: 'arm amortization only', source: 'base'}"
          }
        ]
      }
    },
    {
      "id": "fin",
      "type": "expressionNode",
      "name": "Verdict",
      "position": {
        "x": 560,
        "y": 0
      },
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "eligible",
            "value": "len(reasons ?? []) == 0"
          },
          {
            "id": "e2",
            "key": "reasons",
            "value": "reasons ?? []"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response",
      "position": {
        "x": 840,
        "y": 0
      }
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "tbl"
    },
    {
      "id": "e2",
      "sourceId": "tbl",
      "targetId": "fin"
    },
    {
      "id": "e3",
      "sourceId": "fin",
      "targetId": "out"
    }
  ]
}
$$),
('eligibility.base.fha', 'eligibility', NULL, 'draft', $$
{
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request",
      "position": {
        "x": 0,
        "y": 0
      }
    },
    {
      "id": "termBucket",
      "type": "expressionNode",
      "name": "Term bucket",
      "position": {
        "x": 140,
        "y": 110
      },
      "content": {
        "passThrough": true,
        "expressions": [
          {
            "id": "tb1",
            "key": "termInBucket",
            "value": "((product.termMonths == 360) and (loan.termMonths > 180) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths > 120) and (loan.termMonths <= 180))"
          }
        ]
      }
    },
    {
      "id": "tbl",
      "type": "decisionTableNode",
      "name": "Eligibility rules",
      "position": {
        "x": 280,
        "y": 0
      },
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "Loan type",
            "field": "loan.type"
          },
          {
            "id": "i2",
            "name": "LTV",
            "field": "loan.ltv"
          },
          {
            "id": "i3",
            "name": "FICO",
            "field": "borrower.creditScore"
          },
          {
            "id": "i4",
            "name": "Occupancy",
            "field": "property.occupancy"
          },
          {
            "id": "i5",
            "name": "Units",
            "field": "loan.units"
          },
          {
            "id": "i6",
            "name": "Amortization",
            "field": "loan.amortization"
          },
          {
            "id": "i7",
            "name": "Term in bucket",
            "field": "termInBucket"
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "reason",
            "field": "reasons[]"
          }
        ],
        "rules": [
          {
            "_id": "r1",
            "i1": "!= 'fha'",
            "o1": "{id: 'loanType.mismatch', message: 'loan type must be fha', source: 'base'}"
          },
          {
            "_id": "r2",
            "i2": "> 96.5",
            "o1": "{id: 'ltv.max', message: 'ltv exceeds 96.5%', source: 'base'}"
          },
          {
            "_id": "r3",
            "i3": "< 580",
            "o1": "{id: 'fico.min', message: 'creditScore below 580', source: 'base'}"
          },
          {
            "_id": "r4",
            "i4": "!= 'primary'",
            "o1": "{id: 'occupancy.primary', message: 'fha requires primary occupancy', source: 'base'}"
          },
          {
            "_id": "r5",
            "i5": "> 4",
            "o1": "{id: 'units.max', message: 'max 4 units', source: 'base'}"
          },
          {
            "_id": "r6",
            "i6": "'arm'",
            "o1": "{id: 'amortization.mismatch', message: 'fixed rate only', source: 'base'}"
          },
          {
            "_id": "termBucket",
            "i7": "false",
            "o1": "{id: 'term.bucket', message: 'term outside the product term bucket', source: 'base'}"
          }
        ]
      }
    },
    {
      "id": "fin",
      "type": "expressionNode",
      "name": "Verdict",
      "position": {
        "x": 560,
        "y": 0
      },
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "eligible",
            "value": "len(reasons ?? []) == 0"
          },
          {
            "id": "e2",
            "key": "reasons",
            "value": "reasons ?? []"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response",
      "position": {
        "x": 840,
        "y": 0
      }
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "termBucket"
    },
    {
      "id": "e1b",
      "sourceId": "termBucket",
      "targetId": "tbl"
    },
    {
      "id": "e2",
      "sourceId": "tbl",
      "targetId": "fin"
    },
    {
      "id": "e3",
      "sourceId": "fin",
      "targetId": "out"
    }
  ]
}
$$),
('eligibility.base.va', 'eligibility', NULL, 'draft', $$
{
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request",
      "position": {
        "x": 0,
        "y": 0
      }
    },
    {
      "id": "termBucket",
      "type": "expressionNode",
      "name": "Term bucket",
      "position": {
        "x": 140,
        "y": 110
      },
      "content": {
        "passThrough": true,
        "expressions": [
          {
            "id": "tb1",
            "key": "termInBucket",
            "value": "((product.termMonths == 360) and (loan.termMonths > 180) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths > 120) and (loan.termMonths <= 180))"
          }
        ]
      }
    },
    {
      "id": "tbl",
      "type": "decisionTableNode",
      "name": "Eligibility rules",
      "position": {
        "x": 280,
        "y": 0
      },
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "Loan type",
            "field": "loan.type"
          },
          {
            "id": "i2",
            "name": "LTV",
            "field": "loan.ltv"
          },
          {
            "id": "i3",
            "name": "FICO",
            "field": "borrower.creditScore"
          },
          {
            "id": "i4",
            "name": "Occupancy",
            "field": "property.occupancy"
          },
          {
            "id": "i5",
            "name": "Units",
            "field": "loan.units"
          },
          {
            "id": "i6",
            "name": "Amortization",
            "field": "loan.amortization"
          },
          {
            "id": "i7",
            "name": "Term in bucket",
            "field": "termInBucket"
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "reason",
            "field": "reasons[]"
          }
        ],
        "rules": [
          {
            "_id": "r1",
            "i1": "!= 'va'",
            "o1": "{id: 'loanType.mismatch', message: 'loan type must be va', source: 'base'}"
          },
          {
            "_id": "r2",
            "i2": "> 100",
            "o1": "{id: 'ltv.max', message: 'ltv exceeds 100%', source: 'base'}"
          },
          {
            "_id": "r3",
            "i3": "< 620",
            "o1": "{id: 'fico.min', message: 'creditScore below 620', source: 'base'}"
          },
          {
            "_id": "r4",
            "i4": "!= 'primary'",
            "o1": "{id: 'occupancy.primary', message: 'va requires primary occupancy', source: 'base'}"
          },
          {
            "_id": "r5",
            "i5": "> 4",
            "o1": "{id: 'units.max', message: 'max 4 units', source: 'base'}"
          },
          {
            "_id": "r6",
            "i6": "'arm'",
            "o1": "{id: 'amortization.mismatch', message: 'fixed rate only', source: 'base'}"
          },
          {
            "_id": "termBucket",
            "i7": "false",
            "o1": "{id: 'term.bucket', message: 'term outside the product term bucket', source: 'base'}"
          }
        ]
      }
    },
    {
      "id": "fin",
      "type": "expressionNode",
      "name": "Verdict",
      "position": {
        "x": 560,
        "y": 0
      },
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "eligible",
            "value": "len(reasons ?? []) == 0"
          },
          {
            "id": "e2",
            "key": "reasons",
            "value": "reasons ?? []"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response",
      "position": {
        "x": 840,
        "y": 0
      }
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "termBucket"
    },
    {
      "id": "e1b",
      "sourceId": "termBucket",
      "targetId": "tbl"
    },
    {
      "id": "e2",
      "sourceId": "tbl",
      "targetId": "fin"
    },
    {
      "id": "e3",
      "sourceId": "fin",
      "targetId": "out"
    }
  ]
}
$$),
('eligibility.base.jumbo', 'eligibility', NULL, 'draft', $$
{
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request",
      "position": {
        "x": 0,
        "y": 0
      }
    },
    {
      "id": "termBucket",
      "type": "expressionNode",
      "name": "Term bucket",
      "position": {
        "x": 140,
        "y": 110
      },
      "content": {
        "passThrough": true,
        "expressions": [
          {
            "id": "tb1",
            "key": "termInBucket",
            "value": "((product.termMonths == 360) and (loan.termMonths > 240) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths > 120) and (loan.termMonths <= 180))"
          }
        ]
      }
    },
    {
      "id": "tbl",
      "type": "decisionTableNode",
      "name": "Eligibility rules",
      "position": {
        "x": 280,
        "y": 0
      },
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "Loan type",
            "field": "loan.type"
          },
          {
            "id": "i2",
            "name": "LTV",
            "field": "loan.ltv"
          },
          {
            "id": "i3",
            "name": "FICO",
            "field": "borrower.creditScore"
          },
          {
            "id": "i4",
            "name": "Occupancy",
            "field": "property.occupancy"
          },
          {
            "id": "i5",
            "name": "Units",
            "field": "loan.units"
          },
          {
            "id": "i6",
            "name": "Amortization",
            "field": "loan.amortization"
          },
          {
            "id": "i9",
            "name": "Amount",
            "field": "loan.amount"
          },
          {
            "id": "i7",
            "name": "Term in bucket",
            "field": "termInBucket"
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "reason",
            "field": "reasons[]"
          }
        ],
        "rules": [
          {
            "_id": "r1",
            "i1": "!= 'jumbo'",
            "o1": "{id: 'loanType.mismatch', message: 'loan type must be jumbo', source: 'base'}"
          },
          {
            "_id": "r2",
            "i2": "> 80",
            "o1": "{id: 'ltv.max', message: 'ltv exceeds 80%', source: 'base'}"
          },
          {
            "_id": "r3",
            "i3": "< 700",
            "o1": "{id: 'fico.min', message: 'creditScore below 700', source: 'base'}"
          },
          {
            "_id": "r4",
            "i9": "<= 832750",
            "o1": "{id: 'amount.conformingMin', message: 'amount not above conforming limit', source: 'base'}"
          },
          {
            "_id": "r5",
            "i5": "> 1",
            "o1": "{id: 'units.max', message: 'single unit only', source: 'base'}"
          },
          {
            "_id": "r6",
            "i6": "'arm'",
            "o1": "{id: 'amortization.mismatch', message: 'fixed rate only', source: 'base'}"
          },
          {
            "_id": "termBucket",
            "i7": "false",
            "o1": "{id: 'term.bucket', message: 'term outside the product term bucket', source: 'base'}"
          }
        ]
      }
    },
    {
      "id": "fin",
      "type": "expressionNode",
      "name": "Verdict",
      "position": {
        "x": 560,
        "y": 0
      },
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "eligible",
            "value": "len(reasons ?? []) == 0"
          },
          {
            "id": "e2",
            "key": "reasons",
            "value": "reasons ?? []"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response",
      "position": {
        "x": 840,
        "y": 0
      }
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "termBucket"
    },
    {
      "id": "e1b",
      "sourceId": "termBucket",
      "targetId": "tbl"
    },
    {
      "id": "e2",
      "sourceId": "tbl",
      "targetId": "fin"
    },
    {
      "id": "e3",
      "sourceId": "fin",
      "targetId": "out"
    }
  ]
}
$$),
('eligibility.CONV75ARM', 'eligibility', 'CONV75ARM', 'draft', $$
{
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request",
      "position": {
        "x": 0,
        "y": 0
      }
    },
    {
      "id": "tbl",
      "type": "decisionTableNode",
      "name": "Eligibility rules",
      "position": {
        "x": 280,
        "y": 0
      },
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i8",
            "name": "ARM months",
            "field": "loan.arm.initialFixedMonths"
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "reason",
            "field": "reasons[]"
          }
        ],
        "rules": [
          {
            "_id": "r1",
            "i8": "!= 84",
            "o1": "{id: 'arm.fixedMonths', message: '7/6 ARM only (84mo fixed)', source: 'product'}"
          }
        ]
      }
    },
    {
      "id": "fin",
      "type": "expressionNode",
      "name": "Verdict",
      "position": {
        "x": 560,
        "y": 0
      },
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "eligible",
            "value": "len(reasons ?? []) == 0"
          },
          {
            "id": "e2",
            "key": "reasons",
            "value": "reasons ?? []"
          },
          {
            "id": "e3",
            "key": "product",
            "value": "'CONV75ARM'"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response",
      "position": {
        "x": 840,
        "y": 0
      }
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "tbl"
    },
    {
      "id": "e2",
      "sourceId": "tbl",
      "targetId": "fin"
    },
    {
      "id": "e3",
      "sourceId": "fin",
      "targetId": "out"
    }
  ]
}
$$)
) AS v(key, kind, product_code, status, jdm)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET
  kind = EXCLUDED.kind,
  product_code = EXCLUDED.product_code,
  jdm = EXCLUDED.jdm,
  updated_at = now();

-- MPE-415 migration compatibility: legacy seeds used product decisions that
-- fresh catalogs no longer create. Pre-composition copies emitted bare-string
-- reasons; later thin product layers are now redundant with catalog/search
-- dimensions. Published/draft copies can survive in migrated dev databases and
-- cannot be removed from immutable history. Where such a legacy key already
-- exists, converge the draft to a structured no-op product layer so it composes
-- exactly like the absent product decision in a fresh catalog. Publishing that
-- draft is the intentional immutable-history step.
WITH retired(product_code) AS (
  VALUES ('CONV30'), ('CONV15'), ('FHA30'), ('FHA15'), ('JUMBO30'), ('VA30')
)
INSERT INTO decisions (key, kind, product_code, status, jdm)
SELECT 'eligibility.' || product_code, 'eligibility', product_code, 'draft', $jdm${
  "nodes": [
    {"id": "in", "type": "inputNode", "name": "Request"},
    {"id": "fin", "type": "expressionNode", "name": "No-op product layer", "content": {
      "expressions": [
        {"id": "e1", "key": "eligible", "value": "true"},
        {"id": "e2", "key": "reasons", "value": "reasons ?? []"}
      ]
    }},
    {"id": "out", "type": "outputNode", "name": "Response"}
  ],
  "edges": [
    {"id": "e1", "sourceId": "in", "targetId": "fin"},
    {"id": "e2", "sourceId": "fin", "targetId": "out"}
  ]
}$jdm$
FROM retired
WHERE EXISTS (
  SELECT 1 FROM decisions existing
  WHERE existing.key = 'eligibility.' || retired.product_code
    AND existing.env = 'dev'
)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET
  kind = EXCLUDED.kind,
  product_code = EXCLUDED.product_code,
  jdm = EXCLUDED.jdm,
  updated_at = now();

-- ---------------------------------------------------------------------------
-- MPE-345: program/feature overlays + the matrices they orchestrate.
-- Programs are pure spec artifacts (no compiled form); matrices carry their
-- compiled JDM mirroring MatrixSpec::to_jdm exactly so snapshots load them
-- identically to API-authored rows.
-- ---------------------------------------------------------------------------

INSERT INTO programs (key, status, spec)
SELECT key, status, spec::jsonb FROM (VALUES
('homeReady', 'draft', $${
  "code": "homeReady",
  "name": "Fannie Mae HomeReady",
  "kind": "program",
  "appliesTo": {
    "loanTypes": [
      "conventional"
    ],
    "amortization": [
      "fixed"
    ]
  },
  "attachment": {
    "mode": "both",
    "autoWhen": "borrower.amiRatio <= 80 and loan.purpose == 'purchase'"
  },
  "eligibility": {
    "suppressReasons": [
      "ltv.max"
    ],
    "relax": [
      {
        "reasonId": "ltv.max",
        "when": "loan.ltv > 97",
        "message": "ltv exceeds 97% (HomeReady cap)"
      }
    ],
    "additionalRules": [
      {
        "when": "borrower.amiRatio > 80",
        "reasonId": "ami.max",
        "message": "HomeReady requires AMI <= 80%"
      }
    ]
  },
  "pricing": {
    "suppressGroups": [
      "ficoLtv"
    ],
    "matrices": [
      "llpa.homeReady.cap"
    ]
  }
}$$),
('highBalance', 'draft', $${
  "code": "highBalance",
  "name": "High Balance (Super Conforming)",
  "kind": "program",
  "appliesTo": {
    "loanTypes": [
      "conventional"
    ],
    "agencies": [
      "non-agency"
    ]
  },
  "attachment": {
    "mode": "auto",
    "autoWhen": "loan.amount > limits.conforming"
  },
  "eligibility": {
    "additionalRules": [
      {
        "when": "loan.amount > limits.conforming * 1.5",
        "reasonId": "amount.max",
        "message": "amount exceeds the high-cost ceiling"
      }
    ]
  },
  "pricing": {
    "matrices": [
      "llpa.highBalance.adder"
    ]
  }
}$$)
) AS v(key, status, spec)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now();

INSERT INTO matrices (key, kind, product_code, status, spec, jdm)
SELECT key, kind, product_code, status, spec::jsonb, jdm::jsonb FROM (VALUES
('limits.conforming', 'shared', NULL, 'draft', $${
  "rows": [
    {
      "id": "base",
      "expr": "true"
    },
    {
      "id": "ca",
      "expr": "property.state == 'CA'"
    },
    {
      "id": "hi",
      "expr": "property.state == 'HI'"
    }
  ],
  "cols": [
    {
      "id": "all",
      "expr": "true"
    }
  ],
  "cells": {
    "base:all": 766550,
    "ca:all": 1149825,
    "hi:all": 1149825
  },
  "op": "max"
}$$, $${
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request"
    },
    {
      "id": "mtx",
      "type": "decisionTableNode",
      "name": "Matrix",
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "cell",
            "field": ""
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "adjustment",
            "field": "adjustments[]"
          }
        ],
        "rules": [
          {
            "_id": "base:all",
            "i1": "(true) and (true)",
            "o1": "766550"
          },
          {
            "_id": "ca:all",
            "i1": "(property.state == 'CA') and (true)",
            "o1": "1149825"
          },
          {
            "_id": "hi:all",
            "i1": "(property.state == 'HI') and (true)",
            "o1": "1149825"
          }
        ]
      }
    },
    {
      "id": "agg",
      "type": "expressionNode",
      "name": "Aggregate",
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "adjustments",
            "value": "adjustments ?? []"
          },
          {
            "id": "e2",
            "key": "value",
            "value": "max(adjustments ?? [])"
          },
          {
            "id": "e3",
            "key": "op",
            "value": "'max'"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response"
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "mtx"
    },
    {
      "id": "e2",
      "sourceId": "mtx",
      "targetId": "agg"
    },
    {
      "id": "e3",
      "sourceId": "agg",
      "targetId": "out"
    }
  ]
}$$),
('llpa.fico-ltv', 'llpa', NULL, 'draft', $${
  "rows": [
    {
      "id": "hi",
      "expr": "borrower.creditScore >= 740"
    },
    {
      "id": "mid",
      "expr": "borrower.creditScore >= 700 and borrower.creditScore < 740"
    }
  ],
  "cols": [
    {
      "id": "ltv80",
      "expr": "loan.ltv <= 80"
    },
    {
      "id": "ltv90",
      "expr": "loan.ltv <= 90"
    }
  ],
  "cells": {
    "hi:ltv80": -0.25,
    "hi:ltv90": 0.0,
    "mid:ltv80": -0.125,
    "mid:ltv90": 0.25
  },
  "op": "sum",
  "priority": 50,
  "exclusionGroup": "ficoLtv"
}$$, $${
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request"
    },
    {
      "id": "mtx",
      "type": "decisionTableNode",
      "name": "Matrix",
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "cell",
            "field": ""
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "adjustment",
            "field": "adjustments[]"
          }
        ],
        "rules": [
          {
            "_id": "hi:ltv80",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 80)",
            "o1": "-0.25"
          },
          {
            "_id": "hi:ltv90",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 90)",
            "o1": "0.0"
          },
          {
            "_id": "mid:ltv80",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 80)",
            "o1": "-0.125"
          },
          {
            "_id": "mid:ltv90",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 90)",
            "o1": "0.25"
          }
        ]
      }
    },
    {
      "id": "agg",
      "type": "expressionNode",
      "name": "Aggregate",
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "adjustments",
            "value": "adjustments ?? []"
          },
          {
            "id": "e2",
            "key": "value",
            "value": "sum(adjustments ?? [])"
          },
          {
            "id": "e3",
            "key": "op",
            "value": "'sum'"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response"
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "mtx"
    },
    {
      "id": "e2",
      "sourceId": "mtx",
      "targetId": "agg"
    },
    {
      "id": "e3",
      "sourceId": "agg",
      "targetId": "out"
    }
  ]
}$$),
('llpa.homeReady.cap', 'llpa', NULL, 'draft', $${
  "rows": [
    {
      "id": "hi",
      "expr": "borrower.creditScore >= 740"
    },
    {
      "id": "mid",
      "expr": "borrower.creditScore >= 700 and borrower.creditScore < 740"
    }
  ],
  "cols": [
    {
      "id": "ltv80",
      "expr": "loan.ltv <= 80"
    },
    {
      "id": "ltv95",
      "expr": "loan.ltv <= 95"
    },
    {
      "id": "ltv97",
      "expr": "loan.ltv <= 97"
    }
  ],
  "cells": {
    "hi:ltv80": 0.0,
    "hi:ltv95": -0.125,
    "hi:ltv97": -0.25,
    "mid:ltv80": -0.125,
    "mid:ltv95": -0.375,
    "mid:ltv97": -0.5
  },
  "op": "sum"
}$$, $${
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request"
    },
    {
      "id": "mtx",
      "type": "decisionTableNode",
      "name": "Matrix",
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "cell",
            "field": ""
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "adjustment",
            "field": "adjustments[]"
          }
        ],
        "rules": [
          {
            "_id": "hi:ltv80",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 80)",
            "o1": "0.0"
          },
          {
            "_id": "hi:ltv95",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 95)",
            "o1": "-0.125"
          },
          {
            "_id": "hi:ltv97",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 97)",
            "o1": "-0.25"
          },
          {
            "_id": "mid:ltv80",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 80)",
            "o1": "-0.125"
          },
          {
            "_id": "mid:ltv95",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 95)",
            "o1": "-0.375"
          },
          {
            "_id": "mid:ltv97",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 97)",
            "o1": "-0.5"
          }
        ]
      }
    },
    {
      "id": "agg",
      "type": "expressionNode",
      "name": "Aggregate",
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "adjustments",
            "value": "adjustments ?? []"
          },
          {
            "id": "e2",
            "key": "value",
            "value": "sum(adjustments ?? [])"
          },
          {
            "id": "e3",
            "key": "op",
            "value": "'sum'"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response"
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "mtx"
    },
    {
      "id": "e2",
      "sourceId": "mtx",
      "targetId": "agg"
    },
    {
      "id": "e3",
      "sourceId": "agg",
      "targetId": "out"
    }
  ]
}$$),
('llpa.highBalance.adder', 'llpa', NULL, 'draft', $${
  "rows": [
    {
      "id": "hi",
      "expr": "borrower.creditScore >= 740"
    },
    {
      "id": "mid",
      "expr": "borrower.creditScore >= 700 and borrower.creditScore < 740"
    }
  ],
  "cols": [
    {
      "id": "ltv80",
      "expr": "loan.ltv <= 80"
    },
    {
      "id": "ltv95",
      "expr": "loan.ltv <= 95"
    }
  ],
  "cells": {
    "hi:ltv80": -0.25,
    "hi:ltv95": -0.5,
    "mid:ltv80": -0.75,
    "mid:ltv95": -1.0
  },
  "op": "sum"
}$$, $${
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request"
    },
    {
      "id": "mtx",
      "type": "decisionTableNode",
      "name": "Matrix",
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "cell",
            "field": ""
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "adjustment",
            "field": "adjustments[]"
          }
        ],
        "rules": [
          {
            "_id": "hi:ltv80",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 80)",
            "o1": "-0.25"
          },
          {
            "_id": "hi:ltv95",
            "i1": "(borrower.creditScore >= 740) and (loan.ltv <= 95)",
            "o1": "-0.5"
          },
          {
            "_id": "mid:ltv80",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 80)",
            "o1": "-0.75"
          },
          {
            "_id": "mid:ltv95",
            "i1": "(borrower.creditScore >= 700 and borrower.creditScore < 740) and (loan.ltv <= 95)",
            "o1": "-1.0"
          }
        ]
      }
    },
    {
      "id": "agg",
      "type": "expressionNode",
      "name": "Aggregate",
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "adjustments",
            "value": "adjustments ?? []"
          },
          {
            "id": "e2",
            "key": "value",
            "value": "sum(adjustments ?? [])"
          },
          {
            "id": "e3",
            "key": "op",
            "value": "'sum'"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response"
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "mtx"
    },
    {
      "id": "e2",
      "sourceId": "mtx",
      "targetId": "agg"
    },
    {
      "id": "e3",
      "sourceId": "agg",
      "targetId": "out"
    }
  ]
}$$)
) AS v(key, kind, product_code, status, spec, jdm)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET
  kind = EXCLUDED.kind,
  product_code = EXCLUDED.product_code,
  spec = EXCLUDED.spec,
  jdm = EXCLUDED.jdm,
  updated_at = now();

-- MPE-346: exact-term pricing deltas within bucket-anchored curves. CONV30
-- is the 21-30yr conventional bucket anchor; a 25-year scenario uses its base
-- curve and collects the term25 adjustment. The 20-year row is seeded with
-- the same machinery for the catalog build-out (bucket membership remains a
-- base-eligibility concern).
INSERT INTO matrices (key, kind, product_code, status, spec, jdm)
SELECT key, kind, product_code, status, spec::jsonb, jdm::jsonb FROM (VALUES
('llpa.term.conv30', 'llpa', 'CONV30', 'draft', $${
  "rows": [
    {
      "id": "term20",
      "label": "20-year term",
      "expr": "loan.termMonths == 240"
    },
    {
      "id": "term25",
      "label": "25-year term",
      "expr": "loan.termMonths == 300"
    }
  ],
  "cols": [
    {
      "id": "anchor30",
      "label": "30-year bucket anchor",
      "expr": "product.termMonths == 360"
    }
  ],
  "cells": {
    "term20:anchor30": 0.25,
    "term25:anchor30": 0.125
  },
  "op": "sum",
  "priority": 25
}$$, $${
  "nodes": [
    {
      "id": "in",
      "type": "inputNode",
      "name": "Request"
    },
    {
      "id": "mtx",
      "type": "decisionTableNode",
      "name": "Matrix",
      "content": {
        "hitPolicy": "first",
        "inputs": [
          {
            "id": "i1",
            "name": "cell",
            "field": ""
          }
        ],
        "outputs": [
          {
            "id": "o1",
            "name": "adjustment",
            "field": "adjustments[]"
          }
        ],
        "rules": [
          {
            "_id": "term20:anchor30",
            "i1": "(loan.termMonths == 240) and (product.termMonths == 360)",
            "o1": "0.25"
          },
          {
            "_id": "term25:anchor30",
            "i1": "(loan.termMonths == 300) and (product.termMonths == 360)",
            "o1": "0.125"
          }
        ]
      }
    },
    {
      "id": "agg",
      "type": "expressionNode",
      "name": "Aggregate",
      "content": {
        "expressions": [
          {
            "id": "e1",
            "key": "adjustments",
            "value": "adjustments ?? []"
          },
          {
            "id": "e2",
            "key": "value",
            "value": "sum(adjustments ?? [])"
          },
          {
            "id": "e3",
            "key": "op",
            "value": "'sum'"
          }
        ]
      }
    },
    {
      "id": "out",
      "type": "outputNode",
      "name": "Response"
    }
  ],
  "edges": [
    {
      "id": "e1",
      "sourceId": "in",
      "targetId": "mtx"
    },
    {
      "id": "e2",
      "sourceId": "mtx",
      "targetId": "agg"
    },
    {
      "id": "e3",
      "sourceId": "agg",
      "targetId": "out"
    }
  ]
}$$)
) AS v(key, kind, product_code, status, spec, jdm)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET
  kind = EXCLUDED.kind,
  product_code = EXCLUDED.product_code,
  spec = EXCLUDED.spec,
  jdm = EXCLUDED.jdm,
  updated_at = now();
