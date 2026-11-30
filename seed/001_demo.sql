-- Demo seed: products + per-product eligibility decisions.
-- Runs via `RUN_SEED=1` on the api service after sqlx migrations (idempotent).

-- Per-row idempotent: migration 0009 pre-inserts VA30 before seeding, so a
-- whole-table guard would skip everything on fresh databases. Rate-source
-- columns mirror the migration's mapping: `mnd_label` = MND index base
-- product, `base_product_code`+`rate_adjustment` = derived (FHA15 demos
-- this), neither = manual sheet.
INSERT INTO products (code, name, loan_type, amortization, term_months, description,
                      mnd_label, base_product_code, rate_adjustment, eligibility_base)
VALUES
  ('CONV30',  'Conventional 30-Year Fixed', 'conventional', 'fixed', 360, 'Conforming conventional fixed-rate, 30y', '30 Yr. Fixed', NULL, 0, 'eligibility.base.conventionalFixed'),
  ('CONV15',  'Conventional 15-Year Fixed', 'conventional', 'fixed', 180, 'Conforming conventional fixed-rate, 15y', '15 Yr. Fixed', NULL, 0, 'eligibility.base.conventionalFixed'),
  ('CONV75ARM','Conventional 7/6 ARM',      'conventional', 'arm',   360, 'Conforming conventional ARM, 7y fixed then 6mo adj', '7/6 SOFR ARM', NULL, 0, 'eligibility.base.conventionalArm'),
  ('FHA30',   'FHA 30-Year Fixed',          'fha',          'fixed', 360, 'FHA-insured fixed-rate, 30y', '30 Yr. FHA', NULL, 0, 'eligibility.base.fha'),
  ('JUMBO30', 'Jumbo 30-Year Fixed',        'jumbo',        'fixed', 360, 'Non-conforming jumbo fixed-rate, 30y', '30 Yr. Jumbo', NULL, 0, 'eligibility.base.jumbo'),
  ('VA30',    'VA 30-Year Fixed',           'va',           'fixed', 360, 'VA-guaranteed fixed-rate, 30y', '30 Yr. VA', NULL, 0, 'eligibility.base.va'),
  ('FHA15',   'FHA 15-Year Fixed',          'fha',          'fixed', 180, 'FHA-insured fixed-rate, 15y — derived off FHA30', NULL, 'FHA30', -0.25, 'eligibility.base.fha')
ON CONFLICT (code) DO NOTHING;

-- Eligibility composition (MPE-343): shared base decisions
-- (eligibility.base.<group>) carry the group's fail conditions with
-- source 'base'; per-product decisions are thin (term / ARM-months only)
-- with source 'product'. The pipeline ANDs the verdicts and concatenates
-- reasons base-first. Graph shape per decision:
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
            "i2": "> 97",
            "o1": "{id: 'ltv.max', message: 'ltv exceeds 97%', source: 'base'}"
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
('eligibility.CONV30', 'eligibility', 'CONV30', 'draft', $$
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
            "id": "i7",
            "name": "Term",
            "field": "loan.termMonths"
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
            "i7": "!= 360",
            "o1": "{id: 'term.exact', message: '30-year term only', source: 'product'}"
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
            "value": "'CONV30'"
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
('eligibility.CONV15', 'eligibility', 'CONV15', 'draft', $$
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
            "id": "i7",
            "name": "Term",
            "field": "loan.termMonths"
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
            "i7": "!= 180",
            "o1": "{id: 'term.exact', message: '15-year term only', source: 'product'}"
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
            "value": "'CONV15'"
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
$$),
('eligibility.FHA30', 'eligibility', 'FHA30', 'draft', $$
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
            "id": "i7",
            "name": "Term",
            "field": "loan.termMonths"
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
            "i7": "!= 360",
            "o1": "{id: 'term.exact', message: '30-year term only', source: 'product'}"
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
            "value": "'FHA30'"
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
('eligibility.FHA15', 'eligibility', 'FHA15', 'draft', $$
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
            "id": "i7",
            "name": "Term",
            "field": "loan.termMonths"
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
            "i7": "!= 180",
            "o1": "{id: 'term.exact', message: '15-year term only', source: 'product'}"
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
            "value": "'FHA15'"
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
('eligibility.VA30', 'eligibility', 'VA30', 'draft', $$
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
            "id": "i7",
            "name": "Term",
            "field": "loan.termMonths"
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
            "i7": "!= 360",
            "o1": "{id: 'term.exact', message: '30-year term only', source: 'product'}"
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
            "value": "'VA30'"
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
('eligibility.JUMBO30', 'eligibility', 'JUMBO30', 'draft', $$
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
            "id": "i7",
            "name": "Term",
            "field": "loan.termMonths"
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
            "i7": "!= 360",
            "o1": "{id: 'term.exact', message: '30-year term only', source: 'product'}"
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
            "value": "'JUMBO30'"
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
WHERE NOT EXISTS (SELECT 1 FROM decisions WHERE decisions.key = v.key);
