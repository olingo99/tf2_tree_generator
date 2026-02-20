pub struct Transform {
    pub is_static: bool,
    pub parent_frame: String,
    pub child_frame: String,
    pub translation: [f64; 3],
    pub rotation: [f64; 3],
}

pub struct Frame {
    
}