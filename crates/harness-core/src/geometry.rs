use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ZERO: Point = Point { x: 0.0, y: 0.0 };

    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn from_pair(p: [f64; 2]) -> Self {
        Self { x: p[0], y: p[1] }
    }

    pub fn pair(self) -> [f64; 2] {
        [self.x, self.y]
    }

    pub fn add(self, other: Point) -> Point {
        Point::new(self.x + other.x, self.y + other.y)
    }

    pub fn sub(self, other: Point) -> Point {
        Point::new(self.x - other.x, self.y - other.y)
    }

    pub fn mul(self, s: f64) -> Point {
        Point::new(self.x * s, self.y * s)
    }

    pub fn dot(self, other: Point) -> f64 {
        self.x * other.x + self.y * other.y
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn distance(self, other: Point) -> f64 {
        self.sub(other).length()
    }

    pub fn normalized(self) -> Point {
        let len = self.length();
        if len <= f64::EPSILON {
            Point::ZERO
        } else {
            self.mul(1.0 / len)
        }
    }

    /// Left normal of a direction vector.
    pub fn left_normal(self) -> Point {
        Point::new(-self.y, self.x)
    }

    pub fn angle_deg(self) -> f64 {
        self.y.atan2(self.x).to_degrees()
    }

    pub fn from_angle_deg(deg: f64) -> Point {
        let rad = deg.to_radians();
        Point::new(rad.cos(), rad.sin())
    }

    pub fn lerp(self, other: Point, t: f64) -> Point {
        self.add(other.sub(self).mul(t))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}

impl Bounds {
    pub fn empty() -> Self {
        Self {
            min: Point::new(f64::INFINITY, f64::INFINITY),
            max: Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
        }
    }

    pub fn add_point(&mut self, p: Point) {
        self.min.x = self.min.x.min(p.x);
        self.min.y = self.min.y.min(p.y);
        self.max.x = self.max.x.max(p.x);
        self.max.y = self.max.y.max(p.y);
    }

    pub fn expand(&mut self, margin: f64) {
        self.min.x -= margin;
        self.min.y -= margin;
        self.max.x += margin;
        self.max.y += margin;
    }

    pub fn width(&self) -> f64 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f64 {
        self.max.y - self.min.y
    }

    pub fn is_empty(&self) -> bool {
        !self.min.x.is_finite()
    }
}

pub fn polyline_length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>()
}

pub fn clean_polyline(points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().map(|q| q.distance(p) > 1e-9).unwrap_or(true) {
            out.push(p);
        }
    }
    out
}

fn line_intersection(p: Point, d: Point, q: Point, e: Point) -> Option<Point> {
    let denom = d.x * e.y - d.y * e.x;
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = ((q.x - p.x) * e.y - (q.y - p.y) * e.x) / denom;
    Some(p.add(d.mul(t)))
}

/// Offset an open polyline to its left by `distance`.
pub fn offset_polyline(points: &[Point], distance: f64) -> Vec<Point> {
    let points = clean_polyline(points);
    if points.len() < 2 {
        return points;
    }
    let mut segments: Vec<(Point, Point, Point)> = Vec::new();
    for w in points.windows(2) {
        let dir = w[1].sub(w[0]).normalized();
        let normal = dir.left_normal().mul(distance);
        segments.push((w[0].add(normal), w[1].add(normal), dir));
    }
    let mut out = Vec::with_capacity(points.len());
    out.push(segments[0].0);
    for i in 0..segments.len() - 1 {
        let (a, b, d) = segments[i];
        let (c, e, f) = segments[i + 1];
        let miter = line_intersection(a, d, c, f);
        match miter {
            Some(m) if m.distance(b) <= distance.abs() * 4.0 + 1e-9 => out.push(m),
            _ => {
                // Nearly parallel or too sharp: bridge the gap.
                out.push(b.lerp(c, 0.5));
            }
        }
        let _ = e;
    }
    out.push(segments.last().unwrap().1);
    out
}

pub fn arc_points(
    center: Point,
    radius: f64,
    start_deg: f64,
    end_deg: f64,
    segments: usize,
) -> Vec<Point> {
    let segments = segments.max(1);
    (0..=segments)
        .map(|i| {
            let t = i as f64 / segments as f64;
            let a = (start_deg + (end_deg - start_deg) * t).to_radians();
            center.add(Point::new(a.cos(), a.sin()).mul(radius))
        })
        .collect()
}

/// Turn angle at `b` in degrees: 0 is straight, 180 is a full reversal.
pub fn turn_angle_deg(a: Point, b: Point, c: Point) -> f64 {
    let v1 = b.sub(a).normalized();
    let v2 = c.sub(b).normalized();
    if v1.length() < 0.5 || v2.length() < 0.5 {
        return 0.0;
    }
    let dot = v1.dot(v2).clamp(-1.0, 1.0);
    dot.acos().to_degrees()
}

/// Largest fillet radius that fits in the two adjacent segments at `b`.
pub fn max_fillet_radius(a: Point, b: Point, c: Point) -> Option<f64> {
    let angle = turn_angle_deg(a, b, c);
    if angle < 1e-6 {
        return None;
    }
    let tan_half = (angle / 2.0).to_radians().tan();
    if tan_half <= 1e-9 {
        return None;
    }
    let len = a.distance(b).min(b.distance(c));
    Some(len / tan_half)
}

pub fn point_along(points: &[Point], distance: f64) -> Option<(Point, Point)> {
    let points = clean_polyline(points);
    if points.len() < 2 {
        return None;
    }
    let mut remaining = distance.max(0.0);
    for w in points.windows(2) {
        let len = w[0].distance(w[1]);
        if remaining <= len && len > 1e-9 {
            let dir = w[1].sub(w[0]).normalized();
            return Some((w[0].add(dir.mul(remaining)), dir));
        }
        remaining -= len;
    }
    let last = points[points.len() - 2];
    let end = *points.last().unwrap();
    Some((end, end.sub(last).normalized()))
}

pub fn round_up(value: f64, step: f64) -> f64 {
    if step <= 0.0 {
        return value;
    }
    (value / step).ceil() * step
}
