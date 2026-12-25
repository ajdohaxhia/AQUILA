// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Import the PyTorch SimpleRNN/LSTM JSON export using the existing NAM LSTM runtime.
use serde::Deserialize;

#[derive(Deserialize)]
struct Export {
    model_data: Model,
    state_dict: State,
    sample_rate: Option<f64>,
}

#[derive(Deserialize)]
struct Model {
    model: String,
    unit_type: String,
    input_size: usize,
    output_size: usize,
    num_layers: usize,
    hidden_size: usize,
    skip: u8,
    bias_fl: bool,
    sample_rate: Option<f64>,
}

#[derive(Deserialize)]
struct State {
    #[serde(rename = "rec.weight_ih_l0")]
    input: Vec<Vec<f32>>,
    #[serde(rename = "rec.weight_hh_l0")]
    recurrent: Vec<Vec<f32>>,
    #[serde(rename = "rec.bias_ih_l0")]
    input_bias: Vec<f32>,
    #[serde(rename = "rec.bias_hh_l0")]
    recurrent_bias: Vec<f32>,
    #[serde(rename = "lin.weight")]
    head: Vec<Vec<f32>>,
    #[serde(rename = "lin.bias")]
    head_bias: Vec<f32>,
}

pub(super) fn convert(value: serde_json::Value) -> Result<(String, bool), String> {
    let Export {
        model_data: model,
        state_dict: state,
        sample_rate,
    } = serde_json::from_value(value)
        .map_err(|error| format!("Invalid SimpleRNN JSON model ({error})"))?;
    if model.model != "SimpleRNN"
        || model.unit_type != "LSTM"
        || model.num_layers != 1
        || !matches!(model.input_size, 1 | 2)
        || model.output_size != 1
        || !(1..=64).contains(&model.hidden_size)
        || model.skip > 1
        || !model.bias_fl
    {
        return Err("Choose a mono, single-layer SimpleRNN LSTM JSON capture".into());
    }
    let hidden = model.hidden_size;
    let gates = 4 * hidden;
    let rate = sample_rate.or(model.sample_rate).unwrap_or(44100.0);
    if !rate.is_finite() || !(32000.0..=192000.0).contains(&rate) {
        return Err("JSON capture training rate must be 32–192 kHz".into());
    }
    fn valid(values: &[f32], len: usize) -> bool {
        values.len() == len && values.iter().all(|n| n.is_finite() && n.abs() <= 1e6)
    }
    if state.input.len() != gates
        || !state.input.iter().all(|row| valid(row, model.input_size))
        || state.recurrent.len() != gates
        || !state.recurrent.iter().all(|row| valid(row, hidden))
        || !valid(&state.input_bias, gates)
        || !valid(&state.recurrent_bias, gates)
        || state.head.len() != 1
        || !valid(&state.head[0], hidden)
        || !valid(&state.head_bias, 1)
    {
        return Err("Invalid SimpleRNN LSTM weight dimensions or values".into());
    }
    // PyTorch and NAM use input/forget/cell/output gates in the same row order.
    // The optional second input is a static control at its normalized midpoint.
    let mut weights = Vec::with_capacity(gates * (hidden + 2) + 3 * hidden + 1);
    for (input, recurrent) in state.input.iter().zip(&state.recurrent) {
        weights.push(input[0]);
        weights.extend(recurrent);
    }
    for (row, input) in state.input.iter().enumerate() {
        let condition = input.get(1).copied().unwrap_or_default() * 0.5;
        weights.push(state.input_bias[row] + state.recurrent_bias[row] + condition);
    }
    weights.resize(weights.len() + 2 * hidden, 0.0);
    weights.extend(&state.head[0]);
    weights.extend(state.head_bias);
    let nam = serde_json::json!({
        "version": "0.5.4",
        "architecture": "LSTM",
        "config": {"num_layers": 1, "input_size": 1, "hidden_size": hidden},
        "weights": weights,
        "sample_rate": rate,
    });
    Ok((nam.to_string(), model.skip == 1))
}
