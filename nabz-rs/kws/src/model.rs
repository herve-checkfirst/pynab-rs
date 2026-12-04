//! The keyword model (ONNX, run by tract): features in, one score per
//! class out. The normalisation of the features is inside the model.

use std::path::Path;

use anyhow::{Context, Result};
use tract_onnx::prelude::*;

use crate::features::{FRAMES, MELS};

type Plan = SimplePlan<TypedFact, Box<dyn TypedOp>, Graph<TypedFact, Box<dyn TypedOp>>>;

pub struct Model {
    plan: Plan,
}

impl Model {
    pub fn load(path: &Path) -> Result<Model> {
        let plan = tract_onnx::onnx()
            .model_for_path(path)
            .with_context(|| format!("loading {}", path.display()))?
            .with_input_fact(0, f32::fact([1, 1, FRAMES, MELS]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Model { plan })
    }

    /// Probabilities of the classes for FRAMES × MELS features.
    pub fn classify(&self, features: &[f32]) -> Result<Vec<f32>> {
        let input: Tensor =
            tract_ndarray::Array4::from_shape_vec((1, 1, FRAMES, MELS), features.to_vec())?.into();
        let output = self.plan.run(tvec!(input.into()))?;
        let scores: Vec<f32> = output
            .first()
            .context("no output")?
            .to_array_view::<f32>()?
            .iter()
            .copied()
            .collect();
        // Softmax.
        let max = scores.iter().fold(f32::MIN, |m, s| m.max(*s));
        let exps: Vec<f32> = scores.iter().map(|s| (s - max).exp()).collect();
        let sum: f32 = exps.iter().sum();
        Ok(exps.iter().map(|e| e / sum).collect())
    }
}
