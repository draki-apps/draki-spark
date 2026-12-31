#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

pub(crate) struct Emoji {
    pub glyph: &'static str,
    pub name: &'static str,
    pub popularity: u16,
    pub keywords: &'static [&'static str],
}

pub(crate) struct EmojiHit {
    pub id: String,
    pub glyph: &'static str,
    pub name: &'static str,
    pub subtitle: String,
    pub codepoint: String,
    pub score: i64,
}

static EMOJIS: &[Emoji] = &[
    Emoji {
        glyph: "😀",
        name: "Grinning",
        popularity: 1,
        keywords: &["grinning", "smile", "happy", "face", "开心", "笑脸", "微笑"],
    },
    Emoji {
        glyph: "😂",
        name: "Joy",
        popularity: 2,
        keywords: &["joy", "lol", "laugh", "tears", "笑哭", "哈哈", "开心"],
    },
    Emoji {
        glyph: "❤️",
        name: "Heart",
        popularity: 3,
        keywords: &["heart", "love", "red", "爱心", "红心", "喜欢"],
    },
    Emoji {
        glyph: "👍",
        name: "Thumbs Up",
        popularity: 4,
        keywords: &[
            "thumb", "thumbs", "up", "like", "yes", "ok", "赞", "点赞", "好",
        ],
    },
    Emoji {
        glyph: "🔥",
        name: "Fire",
        popularity: 5,
        keywords: &["fire", "hot", "lit", "flame", "火", "火焰"],
    },
    Emoji {
        glyph: "✅",
        name: "Check",
        popularity: 6,
        keywords: &[
            "check", "done", "tick", "yes", "mark", "对勾", "完成", "正确",
        ],
    },
    Emoji {
        glyph: "🚀",
        name: "Rocket",
        popularity: 7,
        keywords: &["rocket", "launch", "ship", "space", "火箭", "发射"],
    },
    Emoji {
        glyph: "✨",
        name: "Sparkles",
        popularity: 8,
        keywords: &["spark", "sparkle", "shine", "magic", "火花", "闪亮", "星星"],
    },
    Emoji {
        glyph: "🎉",
        name: "Party",
        popularity: 9,
        keywords: &[
            "party",
            "celebrate",
            "tada",
            "popper",
            "庆祝",
            "派对",
            "恭喜",
        ],
    },
    Emoji {
        glyph: "💡",
        name: "Idea",
        popularity: 10,
        keywords: &["idea", "bulb", "light", "tip", "灯泡", "想法", "灵感"],
    },
    Emoji {
        glyph: "⭐",
        name: "Star",
        popularity: 11,
        keywords: &["star", "favorite", "星星", "收藏", "星标"],
    },
    Emoji {
        glyph: "👀",
        name: "Eyes",
        popularity: 12,
        keywords: &["eyes", "look", "see", "眼睛", "看", "注视"],
    },
    Emoji {
        glyph: "😃",
        name: "Smiley",
        popularity: 0,
        keywords: &["smiley", "smile", "happy", "哈哈", "笑"],
    },
    Emoji {
        glyph: "😄",
        name: "Smile",
        popularity: 0,
        keywords: &["smile", "happy", "laugh", "开心", "笑"],
    },
    Emoji {
        glyph: "😁",
        name: "Beaming",
        popularity: 0,
        keywords: &["beaming", "grin", "teeth", "露齿", "笑"],
    },
    Emoji {
        glyph: "😆",
        name: "Laughing",
        popularity: 0,
        keywords: &["laughing", "lol", "haha", "大笑", "哈哈"],
    },
    Emoji {
        glyph: "😅",
        name: "Sweat Smile",
        popularity: 0,
        keywords: &["sweat", "relief", "nervous", "尴尬", "汗"],
    },
    Emoji {
        glyph: "🤣",
        name: "Rofl",
        popularity: 0,
        keywords: &["rofl", "rolling", "laugh", "笑翻", "哈哈"],
    },
    Emoji {
        glyph: "🙂",
        name: "Slight Smile",
        popularity: 0,
        keywords: &["slight", "smile", "okay", "微笑", "还行"],
    },
    Emoji {
        glyph: "😉",
        name: "Wink",
        popularity: 0,
        keywords: &["wink", "flirt", "眨眼", "调皮"],
    },
    Emoji {
        glyph: "😊",
        name: "Blush",
        popularity: 0,
        keywords: &["blush", "happy", "shy", "害羞", "微笑"],
    },
    Emoji {
        glyph: "😇",
        name: "Innocent",
        popularity: 0,
        keywords: &["innocent", "angel", "halo", "天使", "无辜"],
    },
    Emoji {
        glyph: "🥰",
        name: "In Love",
        popularity: 0,
        keywords: &["love", "hearts", "adore", "喜欢", "爱"],
    },
    Emoji {
        glyph: "😍",
        name: "Heart Eyes",
        popularity: 0,
        keywords: &["heart", "eyes", "love", "花痴", "爱心眼"],
    },
    Emoji {
        glyph: "🤩",
        name: "Star Struck",
        popularity: 0,
        keywords: &["starstruck", "excited", "wow", "星星眼", "崇拜"],
    },
    Emoji {
        glyph: "😘",
        name: "Kiss",
        popularity: 0,
        keywords: &["kiss", "love", "飞吻", "亲亲"],
    },
    Emoji {
        glyph: "😗",
        name: "Kissing",
        popularity: 0,
        keywords: &["kissing", "whistle", "亲吻", "嘟嘴"],
    },
    Emoji {
        glyph: "😚",
        name: "Kiss Closed Eyes",
        popularity: 0,
        keywords: &["kiss", "closed", "亲亲", "闭眼"],
    },
    Emoji {
        glyph: "😋",
        name: "Yum",
        popularity: 0,
        keywords: &["yum", "delicious", "tongue", "好吃", "美味"],
    },
    Emoji {
        glyph: "😛",
        name: "Tongue",
        popularity: 0,
        keywords: &["tongue", "playful", "吐舌", "调皮"],
    },
    Emoji {
        glyph: "😜",
        name: "Winking Tongue",
        popularity: 0,
        keywords: &["wink", "tongue", "crazy", "眨眼", "鬼脸"],
    },
    Emoji {
        glyph: "🤪",
        name: "Zany",
        popularity: 0,
        keywords: &["zany", "crazy", "wild", "疯狂", "搞怪"],
    },
    Emoji {
        glyph: "😝",
        name: "Squinting Tongue",
        popularity: 0,
        keywords: &["tongue", "silly", "吐舌", "眯眼"],
    },
    Emoji {
        glyph: "🤑",
        name: "Money Face",
        popularity: 0,
        keywords: &["money", "rich", "dollar", "发财", "钱"],
    },
    Emoji {
        glyph: "🤗",
        name: "Hug",
        popularity: 0,
        keywords: &["hug", "hands", "拥抱", "抱抱"],
    },
    Emoji {
        glyph: "🤭",
        name: "Hand Over Mouth",
        popularity: 0,
        keywords: &["giggle", "oops", "捂嘴", "偷笑"],
    },
    Emoji {
        glyph: "🤫",
        name: "Shush",
        popularity: 0,
        keywords: &["shush", "quiet", "secret", "嘘", "安静"],
    },
    Emoji {
        glyph: "🤔",
        name: "Thinking",
        popularity: 0,
        keywords: &["think", "hmm", "idea", "思考", "想"],
    },
    Emoji {
        glyph: "🫡",
        name: "Salute",
        popularity: 0,
        keywords: &["salute", "respect", "yes", "敬礼", "尊重"],
    },
    Emoji {
        glyph: "🤐",
        name: "Zipper Mouth",
        popularity: 0,
        keywords: &["zipper", "quiet", "secret", "闭嘴", "拉链"],
    },
    Emoji {
        glyph: "🤨",
        name: "Raised Eyebrow",
        popularity: 0,
        keywords: &["eyebrow", "skeptic", "怀疑", "挑眉"],
    },
    Emoji {
        glyph: "😐",
        name: "Neutral",
        popularity: 0,
        keywords: &["neutral", "blank", "面无表情", "中性"],
    },
    Emoji {
        glyph: "😑",
        name: "Expressionless",
        popularity: 0,
        keywords: &["expressionless", "meh", "无语", "冷漠"],
    },
    Emoji {
        glyph: "😶",
        name: "No Mouth",
        popularity: 0,
        keywords: &["silent", "speechless", "无言", "沉默"],
    },
    Emoji {
        glyph: "😏",
        name: "Smirk",
        popularity: 0,
        keywords: &["smirk", "sly", "得意", "坏笑"],
    },
    Emoji {
        glyph: "😒",
        name: "Unamused",
        popularity: 0,
        keywords: &["unamused", "annoyed", "无语", "不屑"],
    },
    Emoji {
        glyph: "🙄",
        name: "Eye Roll",
        popularity: 0,
        keywords: &["eyeroll", "whatever", "翻白眼", "无语"],
    },
    Emoji {
        glyph: "😬",
        name: "Grimace",
        popularity: 0,
        keywords: &["grimace", "awkward", "尴尬", "咧嘴"],
    },
    Emoji {
        glyph: "😮‍💨",
        name: "Exhale",
        popularity: 0,
        keywords: &["exhale", "sigh", "relief", "叹气", "呼气"],
    },
    Emoji {
        glyph: "🤥",
        name: "Lying",
        popularity: 0,
        keywords: &["lie", "pinocchio", "说谎", "骗子"],
    },
    Emoji {
        glyph: "😌",
        name: "Relieved",
        popularity: 0,
        keywords: &["relieved", "calm", "放松", "安心"],
    },
    Emoji {
        glyph: "😔",
        name: "Pensive",
        popularity: 0,
        keywords: &["pensive", "sad", "失落", "沉思"],
    },
    Emoji {
        glyph: "😪",
        name: "Sleepy",
        popularity: 0,
        keywords: &["sleepy", "tired", "困", "想睡"],
    },
    Emoji {
        glyph: "🤤",
        name: "Drooling",
        popularity: 0,
        keywords: &["drool", "hungry", "流口水", "馋"],
    },
    Emoji {
        glyph: "😴",
        name: "Sleeping",
        popularity: 0,
        keywords: &["sleep", "zzz", "睡觉", "困"],
    },
    Emoji {
        glyph: "😷",
        name: "Mask",
        popularity: 0,
        keywords: &["mask", "sick", "doctor", "口罩", "生病"],
    },
    Emoji {
        glyph: "🤒",
        name: "Sick",
        popularity: 0,
        keywords: &["sick", "thermometer", "fever", "发烧", "生病"],
    },
    Emoji {
        glyph: "🤕",
        name: "Hurt",
        popularity: 0,
        keywords: &["hurt", "bandage", "受伤", "绷带"],
    },
    Emoji {
        glyph: "🤢",
        name: "Nauseated",
        popularity: 0,
        keywords: &["nauseated", "sick", "恶心", "想吐"],
    },
    Emoji {
        glyph: "🤮",
        name: "Vomiting",
        popularity: 0,
        keywords: &["vomit", "sick", "呕吐", "恶心"],
    },
    Emoji {
        glyph: "🥵",
        name: "Hot Face",
        popularity: 0,
        keywords: &["hot", "heat", "sweat", "热", "好热"],
    },
    Emoji {
        glyph: "🥶",
        name: "Cold Face",
        popularity: 0,
        keywords: &["cold", "freeze", "冷", "好冷"],
    },
    Emoji {
        glyph: "🥴",
        name: "Woozy",
        popularity: 0,
        keywords: &["woozy", "drunk", "dizzy", "晕", "醉"],
    },
    Emoji {
        glyph: "😵",
        name: "Dizzy",
        popularity: 0,
        keywords: &["dizzy", "spiral", "晕", "头晕"],
    },
    Emoji {
        glyph: "🤯",
        name: "Exploding Head",
        popularity: 0,
        keywords: &["mindblown", "exploding", "震惊", "爆炸头"],
    },
    Emoji {
        glyph: "😎",
        name: "Cool",
        popularity: 0,
        keywords: &["cool", "sunglasses", "酷", "墨镜"],
    },
    Emoji {
        glyph: "🤓",
        name: "Nerd",
        popularity: 0,
        keywords: &["nerd", "geek", "glasses", "书呆子", "极客"],
    },
    Emoji {
        glyph: "🧐",
        name: "Monocle",
        popularity: 0,
        keywords: &["monocle", "inspect", "审视", "单片眼镜"],
    },
    Emoji {
        glyph: "😕",
        name: "Confused",
        popularity: 0,
        keywords: &["confused", "unsure", "困惑", "疑惑"],
    },
    Emoji {
        glyph: "😟",
        name: "Worried",
        popularity: 0,
        keywords: &["worried", "anxious", "担心", "忧虑"],
    },
    Emoji {
        glyph: "🙁",
        name: "Frown",
        popularity: 0,
        keywords: &["frown", "sad", "皱眉", "不开心"],
    },
    Emoji {
        glyph: "☹️",
        name: "Frowning Face",
        popularity: 0,
        keywords: &["frowning", "sad", "unhappy", "难过", "不高兴"],
    },
    Emoji {
        glyph: "😮",
        name: "Open Mouth",
        popularity: 0,
        keywords: &["surprised", "wow", "惊讶", "张嘴"],
    },
    Emoji {
        glyph: "😲",
        name: "Astonished",
        popularity: 0,
        keywords: &["astonished", "shocked", "震惊", "吃惊"],
    },
    Emoji {
        glyph: "😳",
        name: "Flushed",
        popularity: 0,
        keywords: &["flushed", "embarrassed", "脸红", "害羞"],
    },
    Emoji {
        glyph: "🥺",
        name: "Pleading",
        popularity: 0,
        keywords: &["pleading", "puppy", "please", "可怜", "求求"],
    },
    Emoji {
        glyph: "🥹",
        name: "Holding Tears",
        popularity: 0,
        keywords: &["tears", "touched", "感动", "含泪"],
    },
    Emoji {
        glyph: "😨",
        name: "Fearful",
        popularity: 0,
        keywords: &["fear", "scared", "害怕", "恐惧"],
    },
    Emoji {
        glyph: "😰",
        name: "Anxious",
        popularity: 0,
        keywords: &["anxious", "sweat", "焦虑", "紧张"],
    },
    Emoji {
        glyph: "😢",
        name: "Cry",
        popularity: 0,
        keywords: &["cry", "tear", "sad", "哭", "伤心"],
    },
    Emoji {
        glyph: "😭",
        name: "Sob",
        popularity: 0,
        keywords: &["sob", "cry", "bawling", "大哭", "泪"],
    },
    Emoji {
        glyph: "😱",
        name: "Scream",
        popularity: 0,
        keywords: &["scream", "scared", "尖叫", "害怕"],
    },
    Emoji {
        glyph: "😖",
        name: "Confounded",
        popularity: 0,
        keywords: &["confounded", "frustrated", "纠结", "难受"],
    },
    Emoji {
        glyph: "😣",
        name: "Persevere",
        popularity: 0,
        keywords: &["persevere", "struggle", "坚持", "痛苦"],
    },
    Emoji {
        glyph: "😞",
        name: "Disappointed",
        popularity: 0,
        keywords: &["disappointed", "sad", "失望", "难过"],
    },
    Emoji {
        glyph: "😓",
        name: "Downcast",
        popularity: 0,
        keywords: &["downcast", "sweat", "汗", "沮丧"],
    },
    Emoji {
        glyph: "😩",
        name: "Weary",
        popularity: 0,
        keywords: &["weary", "tired", "疲惫", "好累"],
    },
    Emoji {
        glyph: "😫",
        name: "Tired",
        popularity: 0,
        keywords: &["tired", "exhausted", "累", "疲倦"],
    },
    Emoji {
        glyph: "🥱",
        name: "Yawn",
        popularity: 0,
        keywords: &["yawn", "sleepy", "打哈欠", "困"],
    },
    Emoji {
        glyph: "😤",
        name: "Triumph",
        popularity: 0,
        keywords: &["triumph", "huff", "得意", "哼"],
    },
    Emoji {
        glyph: "😡",
        name: "Pouting",
        popularity: 0,
        keywords: &["pouting", "angry", "rage", "生气", "愤怒"],
    },
    Emoji {
        glyph: "😠",
        name: "Angry",
        popularity: 0,
        keywords: &["angry", "mad", "生气", "怒"],
    },
    Emoji {
        glyph: "🤬",
        name: "Cursing",
        popularity: 0,
        keywords: &["cursing", "swear", "骂人", "脏话"],
    },
    Emoji {
        glyph: "😈",
        name: "Imp",
        popularity: 0,
        keywords: &["imp", "devil", "smile", "坏笑", "恶魔"],
    },
    Emoji {
        glyph: "💀",
        name: "Skull",
        popularity: 0,
        keywords: &["skull", "dead", "骷髅", "死亡"],
    },
    Emoji {
        glyph: "☠️",
        name: "Skull Crossbones",
        popularity: 0,
        keywords: &["skull", "crossbones", "danger", "骷髅", "危险"],
    },
    Emoji {
        glyph: "💩",
        name: "Poop",
        popularity: 0,
        keywords: &["poop", "pile", "便便", "屎"],
    },
    Emoji {
        glyph: "🤡",
        name: "Clown",
        popularity: 0,
        keywords: &["clown", "joke", "小丑", "搞笑"],
    },
    Emoji {
        glyph: "👻",
        name: "Ghost",
        popularity: 0,
        keywords: &["ghost", "boo", "鬼", "幽灵"],
    },
    Emoji {
        glyph: "👽",
        name: "Alien",
        popularity: 0,
        keywords: &["alien", "ufo", "外星人", "太空"],
    },
    Emoji {
        glyph: "🤖",
        name: "Robot",
        popularity: 0,
        keywords: &["robot", "bot", "机器人", "机器"],
    },
    Emoji {
        glyph: "👎",
        name: "Thumbs Down",
        popularity: 0,
        keywords: &["thumb", "down", "no", "dislike", "踩", "不好"],
    },
    Emoji {
        glyph: "👌",
        name: "OK Hand",
        popularity: 0,
        keywords: &["ok", "perfect", "hand", "好的", "没问题"],
    },
    Emoji {
        glyph: "✌️",
        name: "Victory",
        popularity: 0,
        keywords: &["victory", "peace", "two", "胜利", "耶"],
    },
    Emoji {
        glyph: "🤞",
        name: "Fingers Crossed",
        popularity: 0,
        keywords: &["fingers", "crossed", "luck", "祈祷", "幸运"],
    },
    Emoji {
        glyph: "🤟",
        name: "Love You Gesture",
        popularity: 0,
        keywords: &["love", "ily", "hand", "爱你", "手势"],
    },
    Emoji {
        glyph: "🤘",
        name: "Rock On",
        popularity: 0,
        keywords: &["rock", "metal", "horns", "摇滚", "牛角"],
    },
    Emoji {
        glyph: "🤙",
        name: "Call Me",
        popularity: 0,
        keywords: &["call", "shaka", "hang loose", "打电话", "沙卡"],
    },
    Emoji {
        glyph: "👋",
        name: "Wave",
        popularity: 0,
        keywords: &["wave", "hello", "bye", "挥手", "你好", "再见"],
    },
    Emoji {
        glyph: "👏",
        name: "Clap",
        popularity: 0,
        keywords: &["clap", "applause", "bravo", "鼓掌", "拍手"],
    },
    Emoji {
        glyph: "🙌",
        name: "Raised Hands",
        popularity: 0,
        keywords: &["raised", "hands", "celebrate", "举手", "耶"],
    },
    Emoji {
        glyph: "👐",
        name: "Open Hands",
        popularity: 0,
        keywords: &["open", "hands", "张开", "双手"],
    },
    Emoji {
        glyph: "🤲",
        name: "Palms Up",
        popularity: 0,
        keywords: &["palms", "offer", "双手", "托起"],
    },
    Emoji {
        glyph: "🤝",
        name: "Handshake",
        popularity: 0,
        keywords: &["handshake", "deal", "agree", "握手", "合作"],
    },
    Emoji {
        glyph: "🙏",
        name: "Pray",
        popularity: 0,
        keywords: &["pray", "please", "thanks", "祈祷", "拜托", "谢谢"],
    },
    Emoji {
        glyph: "✍️",
        name: "Writing",
        popularity: 0,
        keywords: &["write", "sign", "hand", "写字", "签名"],
    },
    Emoji {
        glyph: "💪",
        name: "Muscle",
        popularity: 0,
        keywords: &["muscle", "strong", "flex", "肌肉", "强壮", "加油"],
    },
    Emoji {
        glyph: "🫵",
        name: "Pointing At You",
        popularity: 0,
        keywords: &["point", "you", "指你", "你"],
    },
    Emoji {
        glyph: "👈",
        name: "Point Left",
        popularity: 0,
        keywords: &["point", "left", "左", "指向"],
    },
    Emoji {
        glyph: "👉",
        name: "Point Right",
        popularity: 0,
        keywords: &["point", "right", "右", "指向"],
    },
    Emoji {
        glyph: "👆",
        name: "Point Up",
        popularity: 0,
        keywords: &["point", "up", "上", "指上"],
    },
    Emoji {
        glyph: "👇",
        name: "Point Down",
        popularity: 0,
        keywords: &["point", "down", "下", "指下"],
    },
    Emoji {
        glyph: "✊",
        name: "Raised Fist",
        popularity: 0,
        keywords: &["fist", "power", "拳头", "加油"],
    },
    Emoji {
        glyph: "👊",
        name: "Punch",
        popularity: 0,
        keywords: &["punch", "fist", "bump", "出拳", "碰拳"],
    },
    Emoji {
        glyph: "🤛",
        name: "Left Fist",
        popularity: 0,
        keywords: &["fist", "left", "左拳"],
    },
    Emoji {
        glyph: "🤜",
        name: "Right Fist",
        popularity: 0,
        keywords: &["fist", "right", "右拳"],
    },
    Emoji {
        glyph: "🧡",
        name: "Orange Heart",
        popularity: 0,
        keywords: &["heart", "orange", "橙心", "爱心"],
    },
    Emoji {
        glyph: "💛",
        name: "Yellow Heart",
        popularity: 0,
        keywords: &["heart", "yellow", "黄心", "爱心"],
    },
    Emoji {
        glyph: "💚",
        name: "Green Heart",
        popularity: 0,
        keywords: &["heart", "green", "绿心", "爱心"],
    },
    Emoji {
        glyph: "💙",
        name: "Blue Heart",
        popularity: 0,
        keywords: &["heart", "blue", "蓝心", "爱心"],
    },
    Emoji {
        glyph: "💜",
        name: "Purple Heart",
        popularity: 0,
        keywords: &["heart", "purple", "紫心", "爱心"],
    },
    Emoji {
        glyph: "🖤",
        name: "Black Heart",
        popularity: 0,
        keywords: &["heart", "black", "黑心", "爱心"],
    },
    Emoji {
        glyph: "🤍",
        name: "White Heart",
        popularity: 0,
        keywords: &["heart", "white", "白心", "爱心"],
    },
    Emoji {
        glyph: "🤎",
        name: "Brown Heart",
        popularity: 0,
        keywords: &["heart", "brown", "棕心", "爱心"],
    },
    Emoji {
        glyph: "💔",
        name: "Broken Heart",
        popularity: 0,
        keywords: &["heart", "broken", "sad", "心碎", "失恋"],
    },
    Emoji {
        glyph: "❣️",
        name: "Heart Exclamation",
        popularity: 0,
        keywords: &["heart", "exclamation", "爱心", "感叹"],
    },
    Emoji {
        glyph: "💕",
        name: "Two Hearts",
        popularity: 0,
        keywords: &["hearts", "love", "两颗心", "爱"],
    },
    Emoji {
        glyph: "💖",
        name: "Sparkling Heart",
        popularity: 0,
        keywords: &["heart", "sparkle", "闪亮", "爱心"],
    },
    Emoji {
        glyph: "💗",
        name: "Growing Heart",
        popularity: 0,
        keywords: &["heart", "growing", "心动", "爱心"],
    },
    Emoji {
        glyph: "💓",
        name: "Beating Heart",
        popularity: 0,
        keywords: &["heart", "beat", "心跳", "爱心"],
    },
    Emoji {
        glyph: "💞",
        name: "Revolving Hearts",
        popularity: 0,
        keywords: &["hearts", "revolving", "旋转爱心", "爱"],
    },
    Emoji {
        glyph: "💘",
        name: "Heart Arrow",
        popularity: 0,
        keywords: &["heart", "arrow", "cupid", "丘比特", "爱心"],
    },
    Emoji {
        glyph: "💝",
        name: "Heart Gift",
        popularity: 0,
        keywords: &["heart", "gift", "礼物", "爱心"],
    },
    Emoji {
        glyph: "⚡",
        name: "Zap",
        popularity: 0,
        keywords: &["zap", "lightning", "bolt", "electric", "闪电", "电"],
    },
    Emoji {
        glyph: "🐛",
        name: "Bug",
        popularity: 0,
        keywords: &["bug", "insect", "debug", "虫子", "缺陷", "程序错误"],
    },
    Emoji {
        glyph: "❌",
        name: "Cross",
        popularity: 0,
        keywords: &["cross", "no", "wrong", "cancel", "错误", "取消", "叉"],
    },
    Emoji {
        glyph: "🔒",
        name: "Lock",
        popularity: 0,
        keywords: &["lock", "secure", "private", "锁", "锁定", "安全"],
    },
    Emoji {
        glyph: "🔓",
        name: "Unlock",
        popularity: 0,
        keywords: &["unlock", "open", "解锁", "打开"],
    },
    Emoji {
        glyph: "🔑",
        name: "Key",
        popularity: 0,
        keywords: &["key", "password", "access", "钥匙", "密码"],
    },
    Emoji {
        glyph: "📁",
        name: "Folder",
        popularity: 0,
        keywords: &["folder", "directory", "file", "文件夹", "目录"],
    },
    Emoji {
        glyph: "📂",
        name: "Open Folder",
        popularity: 0,
        keywords: &["folder", "open", "directory", "打开文件夹", "目录"],
    },
    Emoji {
        glyph: "📎",
        name: "Paperclip",
        popularity: 0,
        keywords: &["paperclip", "attachment", "clip", "回形针", "附件"],
    },
    Emoji {
        glyph: "🔍",
        name: "Search",
        popularity: 0,
        keywords: &["search", "find", "magnify", "搜索", "查找", "放大镜"],
    },
    Emoji {
        glyph: "⚙️",
        name: "Gear",
        popularity: 0,
        keywords: &["gear", "settings", "config", "设置", "齿轮", "配置"],
    },
    Emoji {
        glyph: "🛠️",
        name: "Tools",
        popularity: 0,
        keywords: &["tools", "wrench", "hammer", "工具", "修理"],
    },
    Emoji {
        glyph: "📦",
        name: "Package",
        popularity: 0,
        keywords: &["package", "box", "crate", "包裹", "包", "箱子"],
    },
    Emoji {
        glyph: "💻",
        name: "Laptop",
        popularity: 0,
        keywords: &["laptop", "computer", "code", "电脑", "笔记本"],
    },
    Emoji {
        glyph: "🖥️",
        name: "Desktop",
        popularity: 0,
        keywords: &["desktop", "computer", "monitor", "台式机", "显示器"],
    },
    Emoji {
        glyph: "⌨️",
        name: "Keyboard",
        popularity: 0,
        keywords: &["keyboard", "type", "input", "键盘", "输入"],
    },
    Emoji {
        glyph: "🖱️",
        name: "Mouse",
        popularity: 0,
        keywords: &["mouse", "click", "pointer", "鼠标", "点击"],
    },
    Emoji {
        glyph: "🌐",
        name: "Globe",
        popularity: 0,
        keywords: &[
            "globe",
            "web",
            "internet",
            "world",
            "地球",
            "网络",
            "互联网",
        ],
    },
    Emoji {
        glyph: "📡",
        name: "Satellite",
        popularity: 0,
        keywords: &["satellite", "antenna", "signal", "卫星", "天线"],
    },
    Emoji {
        glyph: "🧪",
        name: "Test Tube",
        popularity: 0,
        keywords: &["test", "lab", "experiment", "试管", "实验"],
    },
    Emoji {
        glyph: "🧱",
        name: "Brick",
        popularity: 0,
        keywords: &["brick", "block", "wall", "砖", "方块"],
    },
    Emoji {
        glyph: "📌",
        name: "Pin",
        popularity: 0,
        keywords: &["pin", "pushpin", "save", "图钉", "固定"],
    },
    Emoji {
        glyph: "📝",
        name: "Memo",
        popularity: 0,
        keywords: &["memo", "note", "write", "备忘", "笔记", "记录"],
    },
    Emoji {
        glyph: "🗑️",
        name: "Trash",
        popularity: 0,
        keywords: &["trash", "delete", "bin", "垃圾", "删除"],
    },
    Emoji {
        glyph: "💾",
        name: "Floppy",
        popularity: 0,
        keywords: &["floppy", "save", "disk", "保存", "磁盘"],
    },
    Emoji {
        glyph: "🔧",
        name: "Wrench",
        popularity: 0,
        keywords: &["wrench", "tool", "fix", "扳手", "修理"],
    },
    Emoji {
        glyph: "🔨",
        name: "Hammer",
        popularity: 0,
        keywords: &["hammer", "tool", "build", "锤子", "工具"],
    },
    Emoji {
        glyph: "⚠️",
        name: "Warning",
        popularity: 0,
        keywords: &["warning", "alert", "caution", "警告", "注意"],
    },
    Emoji {
        glyph: "ℹ️",
        name: "Info",
        popularity: 0,
        keywords: &["info", "information", "help", "信息", "提示"],
    },
    Emoji {
        glyph: "❓",
        name: "Question",
        popularity: 0,
        keywords: &["question", "help", "ask", "问题", "疑问"],
    },
    Emoji {
        glyph: "❗",
        name: "Exclamation",
        popularity: 0,
        keywords: &["exclamation", "alert", "bang", "感叹", "注意"],
    },
    Emoji {
        glyph: "💬",
        name: "Speech",
        popularity: 0,
        keywords: &["speech", "comment", "chat", "对话", "评论"],
    },
    Emoji {
        glyph: "🗨️",
        name: "Comment",
        popularity: 0,
        keywords: &["comment", "balloon", "chat", "评论", "气泡"],
    },
    Emoji {
        glyph: "🔗",
        name: "Link",
        popularity: 0,
        keywords: &["link", "url", "chain", "链接", "网址"],
    },
    Emoji {
        glyph: "🏷️",
        name: "Tag",
        popularity: 0,
        keywords: &["tag", "label", "price", "标签", "标记"],
    },
    Emoji {
        glyph: "📊",
        name: "Chart",
        popularity: 0,
        keywords: &["chart", "bar", "stats", "图表", "统计"],
    },
    Emoji {
        glyph: "📈",
        name: "Chart Up",
        popularity: 0,
        keywords: &["chart", "up", "growth", "上涨", "增长"],
    },
    Emoji {
        glyph: "📉",
        name: "Chart Down",
        popularity: 0,
        keywords: &["chart", "down", "decline", "下跌", "下降"],
    },
    Emoji {
        glyph: "🧮",
        name: "Abacus",
        popularity: 0,
        keywords: &["abacus", "math", "count", "算盘", "计算"],
    },
    Emoji {
        glyph: "🧠",
        name: "Brain",
        popularity: 0,
        keywords: &["brain", "mind", "smart", "大脑", "思考"],
    },
    Emoji {
        glyph: "🎯",
        name: "Target",
        popularity: 0,
        keywords: &["target", "goal", "dart", "目标", "靶心"],
    },
    Emoji {
        glyph: "🏆",
        name: "Trophy",
        popularity: 0,
        keywords: &["trophy", "win", "award", "奖杯", "胜利"],
    },
    Emoji {
        glyph: "🎁",
        name: "Gift",
        popularity: 0,
        keywords: &["gift", "present", "box", "礼物", "礼盒"],
    },
    Emoji {
        glyph: "⏰",
        name: "Alarm",
        popularity: 0,
        keywords: &["alarm", "clock", "time", "闹钟", "时间"],
    },
    Emoji {
        glyph: "⏱️",
        name: "Stopwatch",
        popularity: 0,
        keywords: &["stopwatch", "timer", "time", "秒表", "计时"],
    },
    Emoji {
        glyph: "⏳",
        name: "Hourglass",
        popularity: 0,
        keywords: &["hourglass", "time", "wait", "沙漏", "等待"],
    },
    Emoji {
        glyph: "📅",
        name: "Calendar",
        popularity: 0,
        keywords: &["calendar", "date", "schedule", "日历", "日期"],
    },
    Emoji {
        glyph: "🔔",
        name: "Bell",
        popularity: 0,
        keywords: &["bell", "notification", "alert", "铃铛", "通知"],
    },
    Emoji {
        glyph: "🔕",
        name: "Muted Bell",
        popularity: 0,
        keywords: &["mute", "bell", "silent", "静音", "关闭通知"],
    },
    Emoji {
        glyph: "📣",
        name: "Megaphone",
        popularity: 0,
        keywords: &["megaphone", "announce", "loud", "喇叭", "公告"],
    },
    Emoji {
        glyph: "🔊",
        name: "Speaker",
        popularity: 0,
        keywords: &["speaker", "volume", "sound", "音量", "扬声器"],
    },
    Emoji {
        glyph: "🔇",
        name: "Muted",
        popularity: 0,
        keywords: &["muted", "silent", "volume", "静音", "无声"],
    },
    Emoji {
        glyph: "📷",
        name: "Camera",
        popularity: 0,
        keywords: &["camera", "photo", "picture", "相机", "拍照"],
    },
    Emoji {
        glyph: "📸",
        name: "Camera Flash",
        popularity: 0,
        keywords: &["camera", "flash", "photo", "闪光灯", "拍照"],
    },
    Emoji {
        glyph: "🎥",
        name: "Movie",
        popularity: 0,
        keywords: &["movie", "film", "video", "电影", "摄像"],
    },
    Emoji {
        glyph: "🎤",
        name: "Mic",
        popularity: 0,
        keywords: &["mic", "microphone", "sing", "麦克风", "话筒"],
    },
    Emoji {
        glyph: "🎧",
        name: "Headphones",
        popularity: 0,
        keywords: &["headphones", "audio", "music", "耳机", "音乐"],
    },
    Emoji {
        glyph: "📱",
        name: "Phone",
        popularity: 0,
        keywords: &["phone", "mobile", "cell", "手机", "电话"],
    },
    Emoji {
        glyph: "☎️",
        name: "Telephone",
        popularity: 0,
        keywords: &["telephone", "phone", "call", "电话", "座机"],
    },
    Emoji {
        glyph: "📧",
        name: "Email",
        popularity: 0,
        keywords: &["email", "mail", "inbox", "邮件", "邮箱"],
    },
    Emoji {
        glyph: "✉️",
        name: "Envelope",
        popularity: 0,
        keywords: &["envelope", "mail", "letter", "信封", "信件"],
    },
    Emoji {
        glyph: "📬",
        name: "Mailbox",
        popularity: 0,
        keywords: &["mailbox", "mail", "inbox", "邮箱", "收件"],
    },
    Emoji {
        glyph: "🏠",
        name: "Home",
        popularity: 0,
        keywords: &["home", "house", "家", "主页"],
    },
    Emoji {
        glyph: "🏢",
        name: "Office",
        popularity: 0,
        keywords: &["office", "building", "work", "办公楼", "公司"],
    },
    Emoji {
        glyph: "→",
        name: "Right Arrow",
        popularity: 0,
        keywords: &["arrow", "right", "next", "右箭头", "向右"],
    },
    Emoji {
        glyph: "←",
        name: "Left Arrow",
        popularity: 0,
        keywords: &["arrow", "left", "back", "左箭头", "向左"],
    },
    Emoji {
        glyph: "↑",
        name: "Up Arrow",
        popularity: 0,
        keywords: &["arrow", "up", "上箭头", "向上"],
    },
    Emoji {
        glyph: "↓",
        name: "Down Arrow",
        popularity: 0,
        keywords: &["arrow", "down", "下箭头", "向下"],
    },
    Emoji {
        glyph: "↔",
        name: "Left Right Arrow",
        popularity: 0,
        keywords: &["arrow", "horizontal", "左右", "双向"],
    },
    Emoji {
        glyph: "↕",
        name: "Up Down Arrow",
        popularity: 0,
        keywords: &["arrow", "vertical", "上下", "双向"],
    },
    Emoji {
        glyph: "↩",
        name: "Return",
        popularity: 0,
        keywords: &["return", "enter", "back", "回车", "返回"],
    },
    Emoji {
        glyph: "↪",
        name: "Right Hook",
        popularity: 0,
        keywords: &["arrow", "hook", "redo", "转向", "重做"],
    },
    Emoji {
        glyph: "⇥",
        name: "Tab",
        popularity: 0,
        keywords: &["tab", "indent", "keyboard", "制表", "缩进"],
    },
    Emoji {
        glyph: "⎋",
        name: "Escape",
        popularity: 0,
        keywords: &["escape", "esc", "cancel", "退出", "取消"],
    },
    Emoji {
        glyph: "⌘",
        name: "Command",
        popularity: 0,
        keywords: &["command", "cmd", "meta", "mac", "apple", "命令", "苹果"],
    },
    Emoji {
        glyph: "⌥",
        name: "Option",
        popularity: 0,
        keywords: &["option", "alt", "mac", "选项", "替换"],
    },
    Emoji {
        glyph: "⇧",
        name: "Shift",
        popularity: 0,
        keywords: &["shift", "keyboard", "mac", "上档", "转换"],
    },
    Emoji {
        glyph: "⌃",
        name: "Control",
        popularity: 0,
        keywords: &["control", "ctrl", "mac", "控制", "键盘"],
    },
    Emoji {
        glyph: "⌫",
        name: "Delete",
        popularity: 0,
        keywords: &["delete", "backspace", "keyboard", "删除", "退格"],
    },
    Emoji {
        glyph: "⌦",
        name: "Forward Delete",
        popularity: 0,
        keywords: &["delete", "forward", "keyboard", "向前删除"],
    },
    Emoji {
        glyph: "±",
        name: "Plus Minus",
        popularity: 0,
        keywords: &["plus", "minus", "math", "正负", "加减"],
    },
    Emoji {
        glyph: "×",
        name: "Multiply",
        popularity: 0,
        keywords: &["multiply", "times", "math", "乘", "乘号"],
    },
    Emoji {
        glyph: "÷",
        name: "Divide",
        popularity: 0,
        keywords: &["divide", "math", "除", "除号"],
    },
    Emoji {
        glyph: "≈",
        name: "Approximately",
        popularity: 0,
        keywords: &["approximately", "about", "math", "约等于", "大约"],
    },
    Emoji {
        glyph: "≠",
        name: "Not Equal",
        popularity: 0,
        keywords: &["not", "equal", "math", "不等于"],
    },
    Emoji {
        glyph: "≤",
        name: "Less Equal",
        popularity: 0,
        keywords: &["less", "equal", "math", "小于等于"],
    },
    Emoji {
        glyph: "≥",
        name: "Greater Equal",
        popularity: 0,
        keywords: &["greater", "equal", "math", "大于等于"],
    },
    Emoji {
        glyph: "∞",
        name: "Infinity",
        popularity: 0,
        keywords: &["infinity", "math", "forever", "无穷", "无限"],
    },
    Emoji {
        glyph: "√",
        name: "Square Root",
        popularity: 0,
        keywords: &["sqrt", "root", "math", "根号", "平方根"],
    },
    Emoji {
        glyph: "π",
        name: "Pi",
        popularity: 0,
        keywords: &["pi", "math", "circle", "圆周率", "派"],
    },
    Emoji {
        glyph: "∑",
        name: "Sum",
        popularity: 0,
        keywords: &["sum", "sigma", "math", "求和", "西格玛"],
    },
    Emoji {
        glyph: "∏",
        name: "Product",
        popularity: 0,
        keywords: &["product", "math", "连乘", "乘积"],
    },
    Emoji {
        glyph: "∆",
        name: "Delta",
        popularity: 0,
        keywords: &["delta", "change", "math", "德尔塔", "变化"],
    },
    Emoji {
        glyph: "∂",
        name: "Partial",
        popularity: 0,
        keywords: &["partial", "derivative", "math", "偏导", "偏微分"],
    },
    Emoji {
        glyph: "•",
        name: "Bullet",
        popularity: 0,
        keywords: &["bullet", "dot", "list", "圆点", "项目"],
    },
    Emoji {
        glyph: "…",
        name: "Ellipsis",
        popularity: 0,
        keywords: &["ellipsis", "dots", "more", "省略号", "更多"],
    },
    Emoji {
        glyph: "©",
        name: "Copyright",
        popularity: 0,
        keywords: &["copyright", "legal", "版权", "著作权"],
    },
    Emoji {
        glyph: "®",
        name: "Registered",
        popularity: 0,
        keywords: &["registered", "trademark", "注册", "商标"],
    },
    Emoji {
        glyph: "™",
        name: "Trademark",
        popularity: 0,
        keywords: &["trademark", "brand", "商标", "品牌"],
    },
    Emoji {
        glyph: "°",
        name: "Degree",
        popularity: 0,
        keywords: &["degree", "temperature", "math", "度", "温度"],
    },
    Emoji {
        glyph: "µ",
        name: "Micro",
        popularity: 0,
        keywords: &["micro", "mu", "math", "微", "缪"],
    },
    Emoji {
        glyph: "Ω",
        name: "Omega",
        popularity: 0,
        keywords: &["omega", "ohm", "math", "欧姆", "欧米伽"],
    },
    Emoji {
        glyph: "α",
        name: "Alpha",
        popularity: 0,
        keywords: &["alpha", "greek", "math", "阿尔法"],
    },
    Emoji {
        glyph: "β",
        name: "Beta",
        popularity: 0,
        keywords: &["beta", "greek", "math", "贝塔"],
    },
    Emoji {
        glyph: "θ",
        name: "Theta",
        popularity: 0,
        keywords: &["theta", "greek", "math", "西塔"],
    },
    Emoji {
        glyph: "λ",
        name: "Lambda",
        popularity: 0,
        keywords: &["lambda", "greek", "function", "兰姆达", "函数"],
    },
    Emoji {
        glyph: "✓",
        name: "Check Mark",
        popularity: 0,
        keywords: &["check", "tick", "yes", "对号", "勾"],
    },
    Emoji {
        glyph: "✗",
        name: "Ballot X",
        popularity: 0,
        keywords: &["cross", "x", "no", "叉", "错误"],
    },
    Emoji {
        glyph: "☀️",
        name: "Sun",
        popularity: 0,
        keywords: &["sun", "weather", "hot", "太阳", "晴"],
    },
    Emoji {
        glyph: "🌤️",
        name: "Sun Behind Cloud",
        popularity: 0,
        keywords: &["sun", "cloud", "weather", "多云", "晴转"],
    },
    Emoji {
        glyph: "⛅",
        name: "Partly Cloudy",
        popularity: 0,
        keywords: &["cloud", "sun", "weather", "多云", "阴晴"],
    },
    Emoji {
        glyph: "☁️",
        name: "Cloud",
        popularity: 0,
        keywords: &["cloud", "weather", "overcast", "云", "阴天"],
    },
    Emoji {
        glyph: "🌧️",
        name: "Rain",
        popularity: 0,
        keywords: &["rain", "weather", "wet", "下雨", "雨"],
    },
    Emoji {
        glyph: "⛈️",
        name: "Storm",
        popularity: 0,
        keywords: &["storm", "thunder", "weather", "暴风雨", "雷雨"],
    },
    Emoji {
        glyph: "❄️",
        name: "Snow",
        popularity: 0,
        keywords: &["snow", "cold", "weather", "雪", "下雪"],
    },
    Emoji {
        glyph: "🌈",
        name: "Rainbow",
        popularity: 0,
        keywords: &["rainbow", "weather", "pride", "彩虹"],
    },
    Emoji {
        glyph: "☔",
        name: "Umbrella",
        popularity: 0,
        keywords: &["umbrella", "rain", "weather", "雨伞", "下雨"],
    },
    Emoji {
        glyph: "🌙",
        name: "Moon",
        popularity: 0,
        keywords: &["moon", "night", "月亮", "夜晚"],
    },
    Emoji {
        glyph: "🌞",
        name: "Sun Face",
        popularity: 0,
        keywords: &["sun", "face", "morning", "太阳", "笑脸"],
    },
    Emoji {
        glyph: "💧",
        name: "Droplet",
        popularity: 0,
        keywords: &["droplet", "water", "rain", "水滴", "水"],
    },
    Emoji {
        glyph: "🌊",
        name: "Ocean Wave",
        popularity: 0,
        keywords: &["wave", "ocean", "water", "海浪", "波浪"],
    },
    Emoji {
        glyph: "🍎",
        name: "Apple",
        popularity: 0,
        keywords: &["apple", "fruit", "food", "苹果", "水果"],
    },
    Emoji {
        glyph: "☕",
        name: "Coffee",
        popularity: 0,
        keywords: &["coffee", "cafe", "drink", "咖啡", "喝"],
    },
    Emoji {
        glyph: "🍺",
        name: "Beer",
        popularity: 0,
        keywords: &["beer", "drink", "cheers", "啤酒", "干杯"],
    },
    Emoji {
        glyph: "🍕",
        name: "Pizza",
        popularity: 0,
        keywords: &["pizza", "food", "slice", "披萨", "食物"],
    },
    Emoji {
        glyph: "🍔",
        name: "Burger",
        popularity: 0,
        keywords: &["burger", "hamburger", "food", "汉堡", "食物"],
    },
    Emoji {
        glyph: "🍰",
        name: "Cake",
        popularity: 0,
        keywords: &["cake", "dessert", "birthday", "蛋糕", "甜点"],
    },
    Emoji {
        glyph: "🐶",
        name: "Dog",
        popularity: 0,
        keywords: &["dog", "pet", "puppy", "狗", "小狗"],
    },
    Emoji {
        glyph: "🐱",
        name: "Cat",
        popularity: 0,
        keywords: &["cat", "pet", "kitty", "猫", "小猫"],
    },
    Emoji {
        glyph: "🐼",
        name: "Panda",
        popularity: 0,
        keywords: &["panda", "bear", "animal", "熊猫"],
    },
    Emoji {
        glyph: "🐸",
        name: "Frog",
        popularity: 0,
        keywords: &["frog", "animal", "青蛙"],
    },
    Emoji {
        glyph: "🦄",
        name: "Unicorn",
        popularity: 0,
        keywords: &["unicorn", "fantasy", "独角兽"],
    },
    Emoji {
        glyph: "🐝",
        name: "Bee",
        popularity: 0,
        keywords: &["bee", "insect", "honey", "蜜蜂", "蜂蜜"],
    },
    Emoji {
        glyph: "🌸",
        name: "Blossom",
        popularity: 0,
        keywords: &["blossom", "flower", "spring", "樱花", "花"],
    },
    Emoji {
        glyph: "🌲",
        name: "Tree",
        popularity: 0,
        keywords: &["tree", "evergreen", "nature", "树", "松树"],
    },
    Emoji {
        glyph: "⚽",
        name: "Soccer",
        popularity: 0,
        keywords: &["soccer", "football", "sport", "足球", "运动"],
    },
    Emoji {
        glyph: "🏀",
        name: "Basketball",
        popularity: 0,
        keywords: &["basketball", "sport", "篮球", "运动"],
    },
    Emoji {
        glyph: "🎵",
        name: "Music",
        popularity: 0,
        keywords: &["music", "note", "song", "音乐", "音符"],
    },
    Emoji {
        glyph: "🎶",
        name: "Musical Notes",
        popularity: 0,
        keywords: &["music", "notes", "song", "音符", "音乐"],
    },
    Emoji {
        glyph: "▶️",
        name: "Play",
        popularity: 0,
        keywords: &["play", "start", "media", "播放", "开始"],
    },
    Emoji {
        glyph: "⏸️",
        name: "Pause",
        popularity: 0,
        keywords: &["pause", "media", "暂停"],
    },
    Emoji {
        glyph: "⏹️",
        name: "Stop",
        popularity: 0,
        keywords: &["stop", "media", "square", "停止"],
    },
    Emoji {
        glyph: "🔁",
        name: "Repeat",
        popularity: 0,
        keywords: &["repeat", "loop", "media", "重复", "循环"],
    },
    Emoji {
        glyph: "🔀",
        name: "Shuffle",
        popularity: 0,
        keywords: &["shuffle", "random", "media", "随机", "洗牌"],
    },
    Emoji {
        glyph: "🔴",
        name: "Red Circle",
        popularity: 0,
        keywords: &["red", "circle", "dot", "红点", "红色"],
    },
    Emoji {
        glyph: "🟢",
        name: "Green Circle",
        popularity: 0,
        keywords: &["green", "circle", "dot", "绿点", "成功"],
    },
    Emoji {
        glyph: "🟡",
        name: "Yellow Circle",
        popularity: 0,
        keywords: &["yellow", "circle", "dot", "黄点", "黄色"],
    },
    Emoji {
        glyph: "⚪",
        name: "White Circle",
        popularity: 0,
        keywords: &["white", "circle", "dot", "白点", "白色"],
    },
    Emoji {
        glyph: "⚫",
        name: "Black Circle",
        popularity: 0,
        keywords: &["black", "circle", "dot", "黑点", "黑色"],
    },
    Emoji {
        glyph: "🟦",
        name: "Blue Square",
        popularity: 0,
        keywords: &["blue", "square", "蓝色", "方块"],
    },
    Emoji {
        glyph: "🏁",
        name: "Checkered Flag",
        popularity: 0,
        keywords: &["flag", "finish", "race", "终点", "旗帜"],
    },
    Emoji {
        glyph: "🇨🇳",
        name: "China Flag",
        popularity: 0,
        keywords: &["china", "flag", "cn", "中国", "国旗"],
    },
    Emoji {
        glyph: "🇺🇸",
        name: "United States Flag",
        popularity: 0,
        keywords: &["usa", "america", "flag", "us", "美国", "国旗"],
    },
];

pub(crate) fn emoji_title(glyph: &str, name: &str) -> String {
    format!("{glyph}  {name}")
}

pub(crate) fn codepoint_label(glyph: &str) -> String {
    glyph
        .chars()
        .map(|ch| format!("U+{code:04X}", code = u32::from(ch)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn search_emojis(terms: &str, limit: u32) -> Vec<EmojiHit> {
    let limit = bounded_limit(limit, 12, 50);
    let query = terms.trim().to_lowercase();
    if query.is_empty() {
        let mut popular: Vec<&Emoji> = EMOJIS.iter().filter(|emoji| emoji.popularity > 0).collect();
        popular.sort_by_key(|emoji| emoji.popularity);
        return popular
            .into_iter()
            .take(limit)
            .map(|emoji| to_hit(emoji, 2_000 - i64::from(emoji.popularity)))
            .collect();
    }
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut matched: Vec<(&Emoji, i64)> = EMOJIS
        .iter()
        .filter_map(|emoji| score_emoji(emoji, &tokens).map(|score| (emoji, score)))
        .collect();
    matched.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| popularity_key(left.0).cmp(&popularity_key(right.0)))
            .then_with(|| left.0.name.cmp(right.0.name))
    });
    matched
        .into_iter()
        .take(limit)
        .map(|(emoji, score)| to_hit(emoji, score))
        .collect()
}

fn to_hit(emoji: &Emoji, score: i64) -> EmojiHit {
    EmojiHit {
        id: format!("emoji-{}", slug(emoji.name)),
        glyph: emoji.glyph,
        name: emoji.name,
        subtitle: emoji.keywords.join(" · "),
        codepoint: codepoint_label(emoji.glyph),
        score,
    }
}

fn score_emoji(emoji: &Emoji, tokens: &[&str]) -> Option<i64> {
    let mut total = 0;
    for token in tokens {
        let score = token_score(emoji, token);
        if score == 0 {
            return None;
        }
        total += score;
    }
    if total == 0 { None } else { Some(total) }
}

fn token_score(emoji: &Emoji, token: &str) -> i64 {
    if emoji.glyph == token {
        return 500;
    }
    let name = emoji.name.to_ascii_lowercase();
    let mut best = match_text(&name, token, 400, 250, 120);
    for keyword in emoji.keywords {
        let lowered = keyword.to_ascii_lowercase();
        best = best.max(match_text(&lowered, token, 360, 220, 100));
    }
    best
}

fn match_text(haystack: &str, token: &str, exact: i64, prefix: i64, contains: i64) -> i64 {
    if haystack == token {
        exact
    } else if haystack.starts_with(token) {
        prefix
    } else if haystack.contains(token) {
        contains
    } else {
        0
    }
}

fn popularity_key(emoji: &Emoji) -> u16 {
    if emoji.popularity == 0 {
        u16::MAX
    } else {
        emoji.popularity
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn bounded_limit(limit: u32, default: usize, max: usize) -> usize {
    let chosen = if limit == 0 {
        default
    } else {
        usize::try_from(limit).unwrap_or(max)
    };
    chosen.clamp(1, max)
}

#[cfg(target_arch = "wasm32")]
mod guest {
    use super::{EmojiHit, emoji_title, search_emojis};

    wit_bindgen::generate!({
        path: "../../crates/spark-plugin-host/wit",
        world: "spark-plugin",
    });

    use draki::spark_plugin::host;
    use draki::spark_plugin::types::{ActionKind, ItemAction};

    struct EmojiPlugin;

    fn copy_action(id: &str, label: &str, hint: &str, text: &str) -> ItemAction {
        ItemAction {
            id: id.into(),
            label: label.into(),
            shortcut_hint: hint.into(),
            kind: ActionKind::CopyText,
            target: text.into(),
        }
    }

    fn to_item(hit: EmojiHit) -> ResultItem {
        ResultItem {
            id: hit.id,
            title: emoji_title(hit.glyph, hit.name),
            subtitle: hit.subtitle,
            icon_key: "sparkle".into(),
            badge: None,
            path: None,
            preview_text: Some(hit.glyph.into()),
            autocomplete: None,
            score: hit.score,
            primary_action: copy_action("copy", "Copy", "↩", hit.glyph),
            secondary_actions: vec![copy_action(
                "copy-codepoint",
                "Copy Codepoint",
                "⌘C",
                &hit.codepoint,
            )],
        }
    }

    impl Guest for EmojiPlugin {
        fn info() -> PluginInfo {
            PluginInfo {
                id: "emoji".into(),
                name: "Emoji".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                description: "Search and copy Unicode emoji and symbols".into(),
                default_trigger: "em".into(),
                icon_key: "sparkle".into(),
                accent_hex: "#F59E0B".into(),
                placeholder: "Search emoji, e.g. rocket or 火箭".into(),
            }
        }

        fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            Ok(search_emojis(&input.terms, input.limit)
                .into_iter()
                .map(to_item)
                .collect())
        }

        fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
            Err(format!("unsupported action `{action_id}`"))
        }
    }

    export!(EmojiPlugin);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(terms: &str) -> EmojiHit {
        search_emojis(terms, 12).into_iter().next().expect("hit")
    }

    #[test]
    fn catalog_is_large_unique_and_bilingual() {
        assert!(EMOJIS.len() >= 150);
        let mut glyphs = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        let mut popular = Vec::new();
        for emoji in EMOJIS {
            assert!(
                glyphs.insert(emoji.glyph),
                "duplicate glyph {}",
                emoji.glyph
            );
            assert!(names.insert(emoji.name), "duplicate name {}", emoji.name);
            assert!(!emoji.keywords.is_empty());
            assert!(
                emoji
                    .keywords
                    .iter()
                    .any(|kw| kw.chars().any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch)))
            );
            if emoji.popularity > 0 {
                popular.push(emoji.popularity);
            }
        }
        popular.sort_unstable();
        assert_eq!(popular, (1..=12).collect::<Vec<_>>());
    }

    #[test]
    fn empty_query_returns_popular_dozen() {
        let hits = search_emojis("", 12);
        assert_eq!(hits.len(), 12);
        assert_eq!(hits[0].name, "Grinning");
        assert_eq!(hits[0].glyph, "😀");
        assert_eq!(emoji_title(hits[0].glyph, hits[0].name), "😀  Grinning");
        assert!(hits[0].score > hits[11].score);
        assert_eq!(search_emojis("   ", 3).len(), 3);
        assert!(hits.iter().all(|hit| !hit.id.is_empty()
            && !hit.subtitle.is_empty()
            && !hit.codepoint.is_empty()));
    }

    #[test]
    fn ranks_exact_above_prefix_and_substring() {
        let rocket = first("rocket");
        assert_eq!(rocket.name, "Rocket");
        assert_eq!(rocket.glyph, "🚀");
        assert_eq!(rocket.codepoint, "U+1F680");
        assert!(rocket.subtitle.contains("rocket"));
        assert!(rocket.subtitle.contains("火箭"));
        assert_eq!(emoji_title(rocket.glyph, rocket.name), "🚀  Rocket");
        assert_eq!(first("roc").name, "Rocket");
        assert_eq!(first("cket").name, "Rocket");
        assert_eq!(first("火箭").name, "Rocket");
        assert_eq!(first("火").name, "Fire");
        assert_eq!(first("对勾").name, "Check");
        assert_eq!(first("spark").name, "Sparkles");
        assert_eq!(first("火花").name, "Sparkles");
        assert_eq!(first("heart").name, "Heart");
        assert_eq!(first("爱心").name, "Heart");
        assert_eq!(first("bug").name, "Bug");
        assert_eq!(first("虫子").name, "Bug");
        assert_eq!(first("command").name, "Command");
        assert_eq!(first("mac").name, "Command");
        assert_eq!(first("star").name, "Star");
        let star_score = first("star").score;
        let stars = search_emojis("star", 20);
        let struck = stars
            .iter()
            .find(|hit| hit.name == "Star Struck")
            .expect("struck");
        assert!(star_score > struck.score);
    }

    #[test]
    fn codepoints_cover_symbols_and_sequences() {
        assert_eq!(codepoint_label("⌘"), "U+2318");
        assert_eq!(codepoint_label("✅"), "U+2705");
        assert!(codepoint_label("❤️").contains("U+2764"));
        let tools = first("tools");
        assert_eq!(tools.name, "Tools");
        assert!(tools.codepoint.contains(' '));
    }
}
