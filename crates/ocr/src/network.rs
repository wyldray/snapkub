//! One neural network, loaded from ONNX bytes and run with tract on the CPU, on one thread.

use std::{io::Cursor, sync::Arc};

use tract_onnx::prelude::*;

use crate::error::OcrError;

pub struct Network {
    plan: Arc<TypedRunnableModel>,
}

impl Network {
    /// `shape` is the four sizes of the input. `None` is a size that may change from run to run.
    /// The sizes the file itself names are ignored, because the file's guesses clash with ours.
    pub fn load(bytes: &[u8], shape: [Option<usize>; 4]) -> Result<Self, OcrError> {
        let model = tract_onnx::onnx()
            .with_ignore_value_info(true)
            .with_ignore_output_shapes(true)
            .model_for_read(&mut Cursor::new(bytes))
            .map_err(|_| OcrError::Load)?;
        let sizes: Vec<TDim> = shape
            .iter()
            .enumerate()
            .map(|(index, size)| match size {
                Some(size) => TDim::from(*size),
                None => model.symbols.sym(&format!("size{index}")).to_dim(),
            })
            .collect();
        let plan = model
            .with_input_fact(0, InferenceFact::dt_shape(f32::datum_type(), sizes))
            .and_then(|model| model.into_optimized())
            .and_then(|model| model.into_runnable())
            .map_err(|_| OcrError::Load)?;
        Ok(Self { plan })
    }

    /// Runs the network on one input and returns its first answer.
    pub fn run(&self, input: Tensor) -> Result<TValue, OcrError> {
        let mut outputs = self
            .plan
            .run(tvec!(input.into()))
            .map_err(|_| OcrError::Run)?;
        if outputs.is_empty() {
            return Err(OcrError::Shape);
        }
        Ok(outputs.remove(0))
    }
}

/// An empty input of the given sizes, to be filled in place.
pub fn blank_input(shape: &[usize]) -> Result<Tensor, OcrError> {
    Tensor::zero::<f32>(shape).map_err(|_| OcrError::Run)
}

/// Lets `fill` write the numbers of an input.
pub fn fill_input(tensor: &mut Tensor, fill: impl FnOnce(&mut [f32])) -> Result<(), OcrError> {
    let mut view = tensor.try_as_plain_ram_mut().map_err(|_| OcrError::Shape)?;
    let values = view.as_slice_mut::<f32>().map_err(|_| OcrError::Shape)?;
    fill(values);
    Ok(())
}

/// The numbers of an answer, when it has the shape expected. A shape that does not match is an
/// error, so the caller never reads past what the network gave.
pub fn answer_values<'a>(answer: &'a TValue, shape: &[usize]) -> Result<&'a [f32], OcrError> {
    if answer.shape() != shape {
        return Err(OcrError::Shape);
    }
    answer
        .try_as_plain_ram()
        .and_then(|view| view.as_slice::<f32>())
        .map_err(|_| OcrError::Shape)
}
