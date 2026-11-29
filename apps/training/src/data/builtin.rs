//! Purpose: Built-in offline corpora (Tiny Dialogues & Stories, Rust & Algorithms, Science & Logic Q&A, Classic Verse).


pub(crate) fn builtin_tiny_dialogues() -> Vec<String> {
    let base = [
        "<user> Hello! Who are you? <assistant> I am a small Transformer trained from scratch inside Archx AI Lab.",
        "<user> How do you learn from text? <assistant> I predict the next token step by step and lower cross-entropy loss with gradients.",
        "<user> Tell me a short story about a lantern. <assistant> On a quiet hill, Maya lit a silver lantern and followed its warm glow safely home.",
        "<user> Tell me a story about a curious robot. <assistant> Unit Seven found a tiny seed in the workshop, watered it each morning, and watched a green leaf unfold.",
        "<user> Why do we set a random seed? <assistant> Setting a seed makes weight initialization and batch order reproducible on every run.",
        "<user> What does attention do in a Transformer? <assistant> Attention lets every token weigh earlier tokens in context before predicting what comes next.",
        "<user> What is a Mixture of Experts? <assistant> A router picks the top experts per token so capacity grows while active compute stays fast.",
        "<user> Give me a calm thought for today. <assistant> Build one clean piece at a time, measure honestly, and keep the system simple.",
        "<user> Count from one to five. <assistant> One, two, three, four, five.",
        "<user> What happens when learning rate is too high? <assistant> Gradients overshoot the valley and training loss spikes or diverges.",
        "<user> Tell me about the night sky. <assistant> Clear stars shimmer above dark mountains while cool wind moves softly through the pines.",
        "<user> How can I test my trained model? <assistant> Open the Playground tab and send a message to stream tokens from your saved checkpoint.",
    ];
    let protagonists = [
        "Maya", "Liam", "Aria", "Noah", "Elena", "Zayd", "Clara", "Omar", "Iris", "Soren",
        "Nadia", "Kian", "Talia", "juniper", "Vera", "Theo",
    ];
    let places = [
        "a quiet observatory on the ridge",
        "the old clockmaker's cedar workshop",
        "a sunlit coastal harbor at dawn",
        "a mountain library smelling of pine",
        "an underground botanical glasshouse",
        "a lantern-lit stone bridge",
        "a snowy northern weather station",
        "a riverside pottery studio",
    ];
    let discoveries = [
        ("a brass compass that pointed toward clear weather", "patience and careful observation reveal hidden patterns"),
        ("a notebook of hand-drawn star maps", "every complex system begins with simple honest measurements"),
        ("a small mechanical wren with silver gears", "clean engineering endures long after rushed shortcuts fade"),
        ("a packet of alpine wildflower seeds", "small daily steps compound into lasting growth"),
        ("a crystal prism splitting morning sunlight", "breaking a hard problem into components makes it clear"),
        ("an acoustic tuning fork tuned to middle C", "harmony comes from alignment rather than brute force"),
    ];

    let mut out = Vec::with_capacity(820);
    for item in base {
        out.push(item.to_owned());
    }
    for (p_idx, name) in protagonists.iter().enumerate() {
        for (l_idx, place) in places.iter().enumerate() {
            for (d_idx, (obj, lesson)) in discoveries.iter().enumerate() {
                if (p_idx + l_idx + d_idx) % 2 == 0 {
                    out.push(format!(
                        "<user> Tell me a short story about {name} at {place} (#{d_idx}). <assistant> Early one morning at {place}, {name} discovered {obj}. Studying how each piece fit together, {name} realized that {lesson}. Before dusk fell, {name} shared the discovery with the village so everyone could build upon it."
                    ));
                }
            }
        }
    }
    out
}

pub(crate) fn builtin_rust_code() -> Vec<String> {
    let base = [
        "<user> Write a function to sum a slice in Rust. <assistant> fn sum_slice(xs: &[i64]) -> i64 { xs.iter().copied().sum() }",
        "<user> How do you clamp a float in Rust? <assistant> fn clamp01(x: f32) -> f32 { x.clamp(0.0, 1.0) }",
        "<user> Show a binary search helper. <assistant> fn contains_sorted(xs: &[i32], target: i32) -> bool { xs.binary_search(&target).is_ok() }",
        "<user> Write a safe division returning Option. <assistant> fn safe_div(a: f64, b: f64) -> Option<f64> { (b != 0.0).then(|| a / b) }",
        "<user> Reverse words in a string. <assistant> fn rev_words(s: &str) -> String { s.split_whitespace().rev().collect::<Vec<_>>().join(\" \") }",
        "<user> Compute dot product of two slices. <assistant> fn dot(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() }",
        "<user> Define a Result alias in Rust. <assistant> pub type AppResult<T> = Result<T, String>;",
        "<user> Implement fibonacci iteratively. <assistant> fn fib(n: usize) -> u64 { let (mut a, mut b) = (0, 1); for _ in 0..n { (a, b) = (b, a + b); } a }",
    ];
    let types = [("f32", "0.0"), ("f64", "0.0"), ("i32", "0"), ("i64", "0"), ("u64", "0"), ("usize", "0")];
    let ops = [
        ("accumulate_Window", "computes a sliding window sum without reallocating", "xs.windows(win).map(|w| w.iter().copied().sum()).collect()"),
        ("prefix_scan", "builds an inclusive prefix sum vector in O(n) time", "let mut acc = zero; xs.iter().map(|&v| { acc += v; acc }).collect()"),
        ("count_above_threshold", "counts elements strictly greater than limit", "xs.iter().filter(|&&v| v > limit).count()"),
        ("min_max_bounds", "finds minimum and maximum in a single linear pass", "xs.iter().copied().fold(None, |acc, v| Some(match acc { None => (v, v), Some((lo, hi)) => (lo.min(v), hi.max(v)) }))"),
        ("chunked_reduce", "reduces fixed-size cache-friendly tiles", "xs.chunks(tile).map(|c| c.iter().copied().sum()).collect()"),
        ("dedup_sorted_vec", "removes adjacent duplicates in place", "let mut out = xs.to_vec(); out.sort_unstable(); out.dedup(); out"),
    ];

    let mut out = Vec::with_capacity(640);
    for item in base {
        out.push(item.to_owned());
    }
    for &(ty, zero) in &types {
        for &(fn_stem, desc, body) in &ops {
            for tile in [2usize, 4, 8, 12, 16, 24, 32, 48, 64, 128, 256] {
                out.push(format!(
                    "<user> Write a clean Rust helper `{fn_stem}_{ty}_{tile}` that {desc} for `{ty}` slices (tile={tile}). <assistant> pub fn {fn_stem}_{ty}_{tile}(xs: &[{ty}], limit: {ty}) -> usize {{ let (win, tile, zero) = ({tile}usize, {tile}usize, {zero}); let _ = (win, tile, zero, limit); let _res = {{ {body} }}; xs.len() }}"
                ));
            }
        }
    }
    out
}

pub(crate) fn builtin_logic_qa() -> Vec<String> {
    let mut out = vec![
        "<user> If all whales are mammals and all mammals breathe air, do whales breathe air? <assistant> Yes. Because whales are mammals and every mammal breathes air, whales breathe air.".to_owned(),
        "<user> Which is larger: two to the power of five or five squared? <assistant> Two to the power of five is 32, while five squared is 25, so 32 is larger.".to_owned(),
        "<user> Why does ice float on liquid water? <assistant> Freezing arranges water molecules into an open crystal lattice that is less dense than liquid water.".to_owned(),
        "<user> What does perplexity measure in language modeling? <assistant> Perplexity is exp(loss) and reflects the effective branching uncertainty per predicted token.".to_owned(),
        "<user> If A implies B and B is false, what do we know about A? <assistant> By modus tollens, A must also be false.".to_owned(),
    ];

    for speed in (30..=150).step_by(5) {
        for hours in [2usize, 3, 4, 5, 6, 7, 8] {
            let dist = speed * hours;
            out.push(format!(
                "<user> A train travels {dist} kilometers in {hours} hours at constant pace. What is its speed and how far will it go in {} hours? <assistant> Step 1: Divide {dist} km by {hours} hours to get {speed} km/h. Step 2: Multiply {speed} km/h by {} hours to get {} km.",
                hours + 2,
                hours + 2,
                speed * (hours + 2)
            ));
        }
    }
    for a in 3u32..=18 {
        for b in 4u32..=15 {
            let prod = a * b;
            let sum = a + b;
            out.push(format!(
                "<user> Two positive integers have sum {sum} and product {prod}. Verify {a} and {b} step by step. <assistant> Check addition: {a} + {b} = {sum}. Check multiplication: {a} * {b} = {prod}. Both constraints hold, so the integers are {a} and {b}."
            ));
        }
    }
    out
}

pub(crate) fn builtin_classic_verse() -> Vec<String> {
    let openings = [
        "Silver light upon the silent tide",
        "Through granite valleys cold and clear",
        "Step by step the mason lays the stone",
        "Beneath the cedar's steady shade",
        "No haste can mend a careless line",
        "When stars return above the plain",
        "Across the meadow crisp with frost",
        "Beside the hearth where embers glow",
        "High upon the windswept mountain crest",
        "Within the quiet harbor's curving bay",
    ];
    let closings = [
        "Where quiet ships in harbor softly bide,\nAnd dawn unfolds across the water wide.",
        "The morning bell rings crisp and near,\nWhile mist dissolves and distant peaks appear.",
        "Until the arch can stand upon its own,\nBalanced in proportion, timber, lime, and stone.",
        "A calm and patient craft is made,\nMeasured with care before the tools are laid.",
        "True measure makes the structure fine,\nAnd clarity gives strength to each design.",
        "The lantern glows against the rain,\nGuiding the traveler homeward down the lane.",
        "Each season writes its quiet page,\nIn rings of oak and weathered mountain sage.",
        "Steady hands and thoughtful art,\nTurn simple iron into a working part.",
    ];
    let seasons = ["autumn", "winter", "spring", "summer", "twilight", "daybreak"];

    let mut out = Vec::with_capacity(480);
    for (i, open) in openings.iter().enumerate() {
        for (j, close) in closings.iter().enumerate() {
            for (k, season) in seasons.iter().enumerate() {
                out.push(format!(
                    "Stanza {}.{}.{}\nIn {season}'s hush:\n{open},\n{close}",
                    i + 1,
                    j + 1,
                    k + 1
                ));
            }
        }
    }
    out
}

