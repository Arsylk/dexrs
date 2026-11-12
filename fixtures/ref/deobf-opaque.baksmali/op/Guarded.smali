.class public final Lop/Guarded;
.super Ljava/lang/Object;
.source "Guarded.java"


# static fields
.field private static $10:I

.field private static $11:I

.field private static $12:I

.field private static $20:I

.field private static $21:I

.field private static KEY:J

.field private static LOOP:[C

.field private static POOL:[C


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 18
    const/4 v0, 0x0

    sput v0, Lop/Guarded;->$10:I

    .line 19
    const/4 v1, 0x1

    sput v1, Lop/Guarded;->$11:I

    .line 20
    sput v1, Lop/Guarded;->$12:I

    .line 21
    sput v0, Lop/Guarded;->$20:I

    .line 22
    sput v1, Lop/Guarded;->$21:I

    .line 28
    invoke-static {}, Lop/Guarded;->init$0()V

    .line 29
    const/4 v0, 0x4

    new-array v0, v0, [C

    sput-object v0, Lop/Guarded;->LOOP:[C

    .line 30
    const/4 v0, 0x0

    .local v0, "i":I
    :goto_0
    sget-object v1, Lop/Guarded;->LOOP:[C

    array-length v1, v1

    if-ge v0, v1, :cond_0

    .line 31
    sget-object v1, Lop/Guarded;->LOOP:[C

    add-int/lit8 v2, v0, 0x61

    int-to-char v2, v2

    aput-char v2, v1, v0

    .line 30
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 33
    .end local v0    # "i":I
    :cond_0
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 17
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method private static a(CII[Ljava/lang/Object;)V
    .registers 13
    .param p0, "c"    # C
    .param p1, "n"    # I
    .param p2, "off"    # I
    .param p3, "out"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "c",
            "n",
            "off",
            "out"
        }
    .end annotation

    .line 48
    new-array v0, p1, [J

    .line 49
    .local v0, "t":[J
    sget v1, Lop/Guarded;->$11:I

    add-int/lit8 v1, v1, 0x53

    rem-int/lit16 v1, v1, 0x80

    sput v1, Lop/Guarded;->$10:I

    .line 50
    const/4 v1, 0x0

    .local v1, "k":I
    :goto_0
    if-ge v1, p1, :cond_1

    .line 51
    sget v2, Lop/Guarded;->$11:I

    add-int/lit8 v2, v2, 0x3f

    .line 52
    .local v2, "p":I
    rem-int/lit16 v3, v2, 0x80

    sput v3, Lop/Guarded;->$10:I

    .line 53
    rem-int/lit8 v3, v2, 0x2

    if-eqz v3, :cond_0

    .line 54
    move v1, p1

    goto :goto_1

    .line 56
    :cond_0
    sget-object v3, Lop/Guarded;->POOL:[C

    add-int v4, p2, v1

    aget-char v3, v3, v4

    int-to-long v3, v3

    sget-wide v5, Lop/Guarded;->KEY:J

    xor-long/2addr v3, v5

    long-to-int v4, v3

    int-to-char v3, v4

    int-to-long v3, v3

    int-to-long v5, v1

    const-wide v7, -0x88b98f6d1c08ae4L

    mul-long v5, v5, v7

    xor-long/2addr v3, v5

    int-to-long v5, p0

    xor-long/2addr v3, v5

    aput-wide v3, v0, v1

    .line 50
    .end local v2    # "p":I
    :goto_1
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 59
    .end local v1    # "k":I
    :cond_1
    new-array v1, p1, [C

    .line 60
    .local v1, "r":[C
    const/4 v2, 0x0

    .local v2, "k":I
    :goto_2
    if-ge v2, p1, :cond_2

    .line 61
    aget-wide v3, v0, v2

    long-to-int v4, v3

    int-to-char v3, v4

    aput-char v3, v1, v2

    .line 62
    sget v3, Lop/Guarded;->$10:I

    add-int/lit8 v3, v3, 0x6f

    rem-int/lit16 v3, v3, 0x80

    sput v3, Lop/Guarded;->$11:I

    .line 60
    add-int/lit8 v2, v2, 0x1

    goto :goto_2

    .line 64
    .end local v2    # "k":I
    :cond_2
    new-instance v2, Ljava/lang/String;

    invoke-direct {v2, v1}, Ljava/lang/String;-><init>([C)V

    const/4 v3, 0x0

    aput-object v2, p3, v3

    .line 65
    return-void
.end method

.method private static b(CII[Ljava/lang/Object;)V
    .registers 9
    .param p0, "c"    # C
    .param p1, "n"    # I
    .param p2, "off"    # I
    .param p3, "out"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "c",
            "n",
            "off",
            "out"
        }
    .end annotation

    .line 106
    new-array v0, p1, [C

    .line 107
    .local v0, "r":[C
    const/4 v1, 0x0

    .local v1, "k":I
    :goto_0
    if-ge v1, p1, :cond_1

    .line 108
    sget v2, Lop/Guarded;->$12:I

    add-int/lit8 v2, v2, 0x3f

    .line 109
    .local v2, "p":I
    rem-int/lit8 v3, v2, 0x2

    if-eqz v3, :cond_0

    .line 110
    move v1, p1

    goto :goto_1

    .line 112
    :cond_0
    sget-object v3, Lop/Guarded;->POOL:[C

    add-int v4, p2, v1

    aget-char v3, v3, v4

    xor-int/2addr v3, p0

    int-to-char v3, v3

    aput-char v3, v0, v1

    .line 114
    :goto_1
    rem-int/lit16 v3, v2, 0x80

    sput v3, Lop/Guarded;->$12:I

    .line 107
    .end local v2    # "p":I
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 116
    .end local v1    # "k":I
    :cond_1
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    const/4 v2, 0x0

    aput-object v1, p3, v2

    .line 117
    return-void
.end method

.method public static brokenParity()Ljava/lang/String;
    .registers 4

    .line 149
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 150
    .local v0, "o":[Ljava/lang/Object;
    const/16 v1, 0x78

    const/4 v2, 0x3

    const/4 v3, 0x0

    invoke-static {v1, v2, v3, v0}, Lop/Guarded;->d(CII[Ljava/lang/Object;)V

    .line 151
    aget-object v1, v0, v3

    check-cast v1, Ljava/lang/String;

    return-object v1
.end method

.method public static bump()V
    .registers 1

    .line 145
    sget v0, Lop/Guarded;->$20:I

    add-int/lit8 v0, v0, 0x2

    sput v0, Lop/Guarded;->$21:I

    .line 146
    return-void
.end method

.method private static d(CII[Ljava/lang/Object;)V
    .registers 9
    .param p0, "c"    # C
    .param p1, "n"    # I
    .param p2, "off"    # I
    .param p3, "out"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "c",
            "n",
            "off",
            "out"
        }
    .end annotation

    .line 131
    new-array v0, p1, [C

    .line 132
    .local v0, "r":[C
    const/4 v1, 0x0

    .local v1, "k":I
    :goto_0
    if-ge v1, p1, :cond_1

    .line 133
    sget v2, Lop/Guarded;->$21:I

    add-int/lit8 v2, v2, 0x3f

    .line 134
    .local v2, "p":I
    rem-int/lit8 v3, v2, 0x2

    if-eqz v3, :cond_0

    .line 135
    move v1, p1

    goto :goto_1

    .line 137
    :cond_0
    sget-object v3, Lop/Guarded;->POOL:[C

    add-int v4, p2, v1

    aget-char v3, v3, v4

    xor-int/2addr v3, p0

    int-to-char v3, v3

    aput-char v3, v0, v1

    .line 139
    :goto_1
    rem-int/lit16 v3, v2, 0x80

    sput v3, Lop/Guarded;->$20:I

    .line 132
    .end local v2    # "p":I
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 141
    .end local v1    # "k":I
    :cond_1
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    const/4 v2, 0x0

    aput-object v1, p3, v2

    .line 142
    return-void
.end method

.method private static e(I[Ljava/lang/Object;)V
    .registers 5
    .param p0, "n"    # I
    .param p1, "out"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "n",
            "out"
        }
    .end annotation

    .line 155
    new-array v0, p0, [C

    .line 156
    .local v0, "r":[C
    const/4 v1, 0x0

    .local v1, "k":I
    :goto_0
    if-ge v1, p0, :cond_0

    .line 157
    sget-object v2, Lop/Guarded;->LOOP:[C

    aget-char v2, v2, v1

    aput-char v2, v0, v1

    .line 156
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 159
    .end local v1    # "k":I
    :cond_0
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    const/4 v2, 0x0

    aput-object v1, p1, v2

    .line 160
    return-void
.end method

.method public static escapingSlot([Ljava/lang/Object;I)V
    .registers 8
    .param p0, "box"    # [Ljava/lang/Object;
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "box",
            "n"
        }
    .end annotation

    .line 88
    const/4 v0, 0x1

    new-array v1, v0, [Ljava/lang/Object;

    .line 89
    .local v1, "o":[Ljava/lang/Object;
    const-string v2, ""

    invoke-static {v2}, Landroid/text/TextUtils;->getTrimmedLength(Ljava/lang/CharSequence;)I

    move-result v2

    const v3, 0xa1b5

    add-int/2addr v2, v3

    int-to-char v2, v2

    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I

    move-result v3

    shr-int/lit8 v3, v3, 0x8

    rsub-int/lit8 v3, v3, 0x6

    const/4 v4, 0x0

    invoke-static {v4}, Landroid/graphics/Color;->blue(I)I

    move-result v5

    invoke-static {v2, v3, v5, v1}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 90
    new-array v2, p1, [I

    .line 91
    .local v2, "slot":[I
    aput-object v2, p0, v4

    .line 92
    const/4 v3, 0x7

    aput v3, v2, v4

    .line 93
    aget-object v3, v1, v4

    check-cast v3, Ljava/lang/String;

    invoke-virtual {v3}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v3

    aput-object v3, p0, v0

    .line 94
    return-void
.end method

.method static init$0()V
    .registers 4

    .line 37
    const/16 v0, 0x1d

    new-array v1, v0, [C

    .line 39
    .local v1, "c":[C
    :try_start_0
    const-string v2, "G\u00b02\u00b0\u00ad\u0094\u0018\u00fc\u0093\u00db\u000en\u00e5\u00ee\u0090\u00f3\u000f\u00d1\u00ba\u00b11\u009e\u00acc[F\u00e6H\u0093[\u000cu\u00b9\u000f26\u00af\u00ccX\u00e5\u00d5\u00c3N\u00a6\u00fb\u00a6u\u001f\u00ee_\u009b\u000c\u0014,\u0081\u00cd:\u00e9"

    const-string v3, "ISO-8859-1"

    invoke-virtual {v2, v3}, Ljava/lang/String;->getBytes(Ljava/lang/String;)[B

    move-result-object v2

    invoke-static {v2}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;

    move-result-object v2

    invoke-virtual {v2}, Ljava/nio/ByteBuffer;->asCharBuffer()Ljava/nio/CharBuffer;

    move-result-object v2

    const/4 v3, 0x0

    invoke-virtual {v2, v1, v3, v0}, Ljava/nio/CharBuffer;->get([CII)Ljava/nio/CharBuffer;

    .line 40
    sput-object v1, Lop/Guarded;->POOL:[C

    .line 41
    const-wide v2, 0x5deece66dL

    sput-wide v2, Lop/Guarded;->KEY:J
    :try_end_0
    .catch Ljava/io/UnsupportedEncodingException; {:try_start_0 .. :try_end_0} :catch_0

    .line 44
    nop

    .line 45
    return-void

    .line 42
    :catch_0
    move-exception v0

    .line 43
    .local v0, "e":Ljava/io/UnsupportedEncodingException;
    new-instance v2, Ljava/lang/IllegalStateException;

    invoke-direct {v2, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/Throwable;)V

    throw v2
.end method

.method private static l([II[Ljava/lang/Object;)V
    .registers 7
    .param p0, "data"    # [I
    .param p1, "n"    # I
    .param p2, "out"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "data",
            "n",
            "out"
        }
    .end annotation

    .line 185
    new-array v0, p1, [C

    .line 186
    .local v0, "r":[C
    const/4 v1, 0x0

    .local v1, "k":I
    :goto_0
    if-ge v1, p1, :cond_0

    .line 187
    aget v2, p0, v1

    invoke-static {v1}, Lop/Leaky;->f(I)I

    move-result v3

    sub-int/2addr v2, v3

    int-to-char v2, v2

    aput-char v2, v0, v1

    .line 186
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 189
    .end local v1    # "k":I
    :cond_0
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    const/4 v2, 0x0

    aput-object v1, p2, v2

    .line 190
    return-void
.end method

.method public static leakySingleton()Ljava/lang/String;
    .registers 5

    .line 194
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 195
    .local v0, "o":[Ljava/lang/Object;
    const/16 v1, 0x68

    const/16 v2, 0x73

    const/16 v3, 0x71

    const/16 v4, 0x6b

    filled-new-array {v3, v4, v1, v2}, [I

    move-result-object v1

    const/4 v2, 0x4

    invoke-static {v1, v2, v0}, Lop/Guarded;->l([II[Ljava/lang/Object;)V

    .line 196
    const/4 v1, 0x0

    aget-object v1, v0, v1

    check-cast v1, Ljava/lang/String;

    return-object v1
.end method

.method public static loopPool()Ljava/lang/String;
    .registers 2

    .line 163
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 164
    .local v0, "o":[Ljava/lang/Object;
    const/4 v1, 0x4

    invoke-static {v1, v0}, Lop/Guarded;->e(I[Ljava/lang/Object;)V

    .line 165
    const/4 v1, 0x0

    aget-object v1, v0, v1

    check-cast v1, Ljava/lang/String;

    return-object v1
.end method

.method public static notOpaque()Ljava/lang/String;
    .registers 5

    .line 100
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 101
    .local v0, "o":[Ljava/lang/Object;
    invoke-static {}, Landroid/os/SystemClock;->uptimeMillis()J

    move-result-wide v1

    const-wide/16 v3, 0x7

    rem-long/2addr v1, v3

    long-to-int v2, v1

    int-to-char v1, v2

    const/4 v2, 0x6

    const/4 v3, 0x0

    invoke-static {v1, v2, v3, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 102
    aget-object v1, v0, v3

    check-cast v1, Ljava/lang/String;

    return-object v1
.end method

.method public static observedCounter()Ljava/lang/String;
    .registers 4

    .line 125
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 126
    .local v0, "o":[Ljava/lang/Object;
    const/16 v1, 0x78

    const/4 v2, 0x3

    const/4 v3, 0x0

    invoke-static {v1, v2, v3, v0}, Lop/Guarded;->b(CII[Ljava/lang/Object;)V

    .line 127
    aget-object v1, v0, v3

    check-cast v1, Ljava/lang/String;

    return-object v1
.end method

.method public static peek()I
    .registers 1

    .line 121
    sget v0, Lop/Guarded;->$12:I

    return v0
.end method

.method private static s([II[Ljava/lang/Object;)V
    .registers 7
    .param p0, "data"    # [I
    .param p1, "n"    # I
    .param p2, "out"    # [Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "data",
            "n",
            "out"
        }
    .end annotation

    .line 171
    new-array v0, p1, [C

    .line 172
    .local v0, "r":[C
    const/4 v1, 0x0

    .local v1, "k":I
    :goto_0
    if-ge v1, p1, :cond_0

    .line 173
    aget v2, p0, v1

    invoke-static {v1}, Lop/Sbox;->f(I)I

    move-result v3

    sub-int/2addr v2, v3

    int-to-char v2, v2

    aput-char v2, v0, v1

    .line 172
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 175
    .end local v1    # "k":I
    :cond_0
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    const/4 v2, 0x0

    aput-object v1, p2, v2

    .line 176
    return-void
.end method

.method public static use1()Ljava/lang/String;
    .registers 5

    .line 68
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 69
    .local v0, "o":[Ljava/lang/Object;
    const-string v1, ""

    invoke-static {v1}, Landroid/text/TextUtils;->getTrimmedLength(Ljava/lang/CharSequence;)I

    move-result v1

    const v2, 0xa1b5

    add-int/2addr v1, v2

    int-to-char v1, v1

    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I

    move-result v2

    shr-int/lit8 v2, v2, 0x8

    rsub-int/lit8 v2, v2, 0x6

    const/4 v3, 0x0

    invoke-static {v3}, Landroid/graphics/Color;->blue(I)I

    move-result v4

    invoke-static {v1, v2, v4, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 70
    aget-object v1, v0, v3

    check-cast v1, Ljava/lang/String;

    invoke-virtual {v1}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static use2()Ljava/lang/String;
    .registers 5

    .line 74
    const/4 v0, 0x1

    new-array v1, v0, [Ljava/lang/Object;

    .line 76
    .local v1, "o":[Ljava/lang/Object;
    invoke-static {}, Landroid/view/KeyEvent;->getModifierMetaStateMask()I

    move-result v2

    int-to-byte v2, v2

    add-int/lit16 v2, v2, 0x3e8

    int-to-char v2, v2

    const-string v3, ""

    const/16 v4, 0x30

    invoke-static {v3, v4}, Landroid/text/TextUtils;->indexOf(Ljava/lang/CharSequence;C)I

    move-result v3

    rsub-int/lit8 v3, v3, 0x6

    sub-int/2addr v3, v0

    const/4 v0, 0x7

    invoke-static {v2, v0, v3, v1}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 77
    const/4 v0, 0x0

    aget-object v0, v1, v0

    check-cast v0, Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static use3()Ljava/lang/String;
    .registers 5

    .line 81
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 82
    .local v0, "o":[Ljava/lang/Object;
    const/4 v1, 0x0

    invoke-static {v1, v1, v1}, Landroid/graphics/Color;->rgb(III)I

    move-result v2

    const v3, 0x1000044

    add-int/2addr v2, v3

    int-to-char v2, v2

    invoke-static {}, Landroid/view/ViewConfiguration;->getDoubleTapTimeout()I

    move-result v3

    shr-int/lit8 v3, v3, 0x10

    rsub-int/lit8 v3, v3, 0x10

    const/16 v4, 0xd

    invoke-static {v2, v3, v4, v0}, Lop/Guarded;->a(CII[Ljava/lang/Object;)V

    .line 83
    aget-object v1, v0, v1

    check-cast v1, Ljava/lang/String;

    invoke-virtual {v1}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static use4()Ljava/lang/String;
    .registers 3

    .line 179
    const/4 v0, 0x1

    new-array v0, v0, [Ljava/lang/Object;

    .line 180
    .local v0, "o":[Ljava/lang/Object;
    const/4 v1, 0x7

    new-array v2, v1, [I

    fill-array-data v2, :array_0

    invoke-static {v2, v1, v0}, Lop/Guarded;->s([II[Ljava/lang/Object;)V

    .line 181
    const/4 v1, 0x0

    aget-object v1, v0, v1

    check-cast v1, Ljava/lang/String;

    invoke-virtual {v1}, Ljava/lang/String;->intern()Ljava/lang/String;

    move-result-object v1

    return-object v1

    :array_0
    .array-data 4
        0x8d
        0x80
        0x8f
        0x9c
        0x4b
        0x91
        0x8f
    .end array-data
.end method
