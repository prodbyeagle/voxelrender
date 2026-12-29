use super::*;

fn incoming(bricks_in_layers: Vec<usize>) -> Incoming {
    let bricks = bricks_in_layers.iter().sum();
    Incoming {
        update: RingUpdate {
            level: 0,
            origin: [0; 3],
            filled: [[0; 3], [RING_CELLS as i32; 3]],
            cells: Vec::new().into(),
            water: Vec::new(),
            bricks: vec![(0, Brick::default()); bricks],
            bricks_in_layers,
            freed: Vec::new(),
        },
        slot: 0,
        bricks,
        cells: CELLS,
        layer: 0,
    }
}

/// Goes through all layers, and returns how many each frame gets.
fn frames(mut ring: Incoming) -> Vec<usize> {
    let mut frames = Vec::new();
    while ring.layer < RING_CELLS {
        let layers = ring.next_layers();
        ring.layer += layers;
        frames.push(layers);
    }
    frames
}

#[test]
fn layers_without_new_bricks_take_no_extra_frames() {
    assert_eq!(frames(incoming(vec![0; RING_CELLS])), [RING_CELLS]);
    let mut one = vec![0; RING_CELLS];
    one[100] = MESH_BRICKS;
    assert_eq!(frames(incoming(one)), [RING_CELLS]);
}

#[test]
fn many_new_bricks_are_spread_over_frames() {
    let ring = incoming(vec![MESH_BRICKS / 10; RING_CELLS]);
    assert_eq!(ring.frames_left(), RING_CELLS / 10);
    let frames = frames(ring);
    assert!(frames[..19].iter().all(|layers| *layers == 10));
    assert_eq!(frames[19..], [2]);
}

/// A single layer may have more than fits in a frame, and still has to be done.
#[test]
fn a_layer_that_is_too_full_gets_a_frame_of_its_own() {
    let frames = frames(incoming(vec![MESH_BRICKS + 1; RING_CELLS]));
    assert_eq!(frames, [1; RING_CELLS]);
}
