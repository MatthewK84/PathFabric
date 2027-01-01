// eslint.config.js -- Strict Code Standards Configuration (ESLint flat config)
// Requires: eslint @typescript-eslint/parser @typescript-eslint/eslint-plugin eslint-config-prettier
import tseslint from "typescript-eslint";
import prettier from "eslint-config-prettier";

export default tseslint.config(
  { ignores: ["dist", "src/wasm", "eslint.config.js"] },
  // Base recommended rules
  ...tseslint.configs.strictTypeChecked,
  ...tseslint.configs.stylisticTypeChecked,

  // Prettier compatibility (disables formatting rules that conflict)
  prettier,

  {
    languageOptions: {
      parserOptions: {
        projectService: true,
      },
    },
    rules: {
      // --- P1: Simple flow control ---
      "max-depth": ["error", 3],
      complexity: ["error", 10],
      "no-else-return": "error",

      // --- P2: No global/shared mutable state ---
      "no-var": "error",
      "prefer-const": "error",

      // --- P3: No unsafe/legacy features ---
      "no-eval": "error",
      "no-implied-eval": "error",
      "no-new-func": "error",
      "no-with": "error",
      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/no-non-null-assertion": "error",
      "@typescript-eslint/no-unsafe-assignment": "error",
      "@typescript-eslint/no-unsafe-call": "error",
      "@typescript-eslint/no-unsafe-member-access": "error",
      "@typescript-eslint/no-unsafe-return": "error",
      "no-restricted-globals": ["error", "event", "fdescribe"],

      // --- P4: Strict scoping ---
      "no-shadow": "off",
      "@typescript-eslint/no-shadow": "error",
      "no-unused-vars": "off",
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", varsIgnorePattern: "^_" },
      ],
      "block-scoped-var": "error",

      // --- P7: Small, focused functions ---
      "max-lines-per-function": ["error", { max: 50, skipBlankLines: true, skipComments: true }],

      // --- P8: Explicit data declarations ---
      "@typescript-eslint/explicit-function-return-type": ["error", { allowExpressions: true }],
      "@typescript-eslint/explicit-module-boundary-types": "error",

      // --- P9: Standardized error handling ---
      "no-throw-literal": "off",
      "@typescript-eslint/only-throw-error": "error",
      "@typescript-eslint/no-floating-promises": "error",
      "@typescript-eslint/no-misused-promises": "error",
      "prefer-promise-reject-errors": "error",

      // --- P10: No prototype mutation ---
      "no-extend-native": "error",
      "no-prototype-builtins": "error",
    },
  },

  // Relaxations for test files
  {
    files: ["**/*.test.ts", "**/*.spec.ts"],
    rules: {
      "max-lines-per-function": "off",
      "@typescript-eslint/no-unused-vars": ["warn", { argsIgnorePattern: "^_" }],
    },
  },
);
