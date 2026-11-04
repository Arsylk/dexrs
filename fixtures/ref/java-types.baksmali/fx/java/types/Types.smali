.class public Lfx/java/types/Types;
.super Ljava/lang/Object;
.source "Types.java"


# static fields
.field public static sb:B

.field public static sc:C

.field public static sd:D

.field public static sf:F

.field public static si:I

.field public static sl:J

.field public static so:Ljava/lang/Object;

.field public static ss:S

.field public static sz:Z


# instance fields
.field public b:B

.field public c:C

.field public d:D

.field public f:F

.field public i:I

.field public ia:[I

.field public l:J

.field public la:[[J

.field public o:Ljava/lang/Object;

.field public s:S

.field public str:Ljava/lang/String;

.field public z:Z


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static boolOps(ZZ)Z
    .registers 7
    .param p0, "a"    # Z
    .param p1, "b"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 150
    and-int v0, p0, p1

    .line 151
    .local v0, "and":Z
    or-int v1, p0, p1

    .line 152
    .local v1, "or":Z
    xor-int v2, p0, p1

    .line 153
    .local v2, "xor":Z
    xor-int/lit8 v3, p0, 0x1

    .line 154
    .local v3, "not":Z
    and-int v4, v1, v2

    or-int/2addr v4, v0

    or-int/2addr v4, v3

    return v4
.end method

.method public static boxAll(ZBCSIJFD)[Ljava/lang/Object;
    .registers 18
    .param p0, "z"    # Z
    .param p1, "b"    # B
    .param p2, "c"    # C
    .param p3, "s"    # S
    .param p4, "i"    # I
    .param p5, "l"    # J
    .param p7, "f"    # F
    .param p8, "d"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "z",
            "b",
            "c",
            "s",
            "i",
            "l",
            "f",
            "d"
        }
    .end annotation

    .line 216
    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object v0

    invoke-static {p1}, Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;

    move-result-object v1

    invoke-static {p2}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    move-result-object v2

    invoke-static {p3}, Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;

    move-result-object v3

    invoke-static {p4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    invoke-static {p5, p6}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object v5

    invoke-static {p7}, Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;

    move-result-object v6

    invoke-static/range {p8 .. p9}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v7

    filled-new-array/range {v0 .. v7}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public static byteOps(BB)B
    .registers 5
    .param p0, "a"    # B
    .param p1, "b"    # B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 123
    add-int v0, p0, p1

    int-to-byte v0, v0

    .line 124
    .local v0, "sum":B
    and-int v1, p0, p1

    int-to-byte v1, v1

    .line 125
    .local v1, "and":B
    xor-int v2, v0, v1

    int-to-byte v2, v2

    return v2
.end method

.method public static casts(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 10
    .param p0, "o"    # Ljava/lang/Object;
    .param p1, "p"    # Ljava/lang/Object;
    .param p2, "q"    # Ljava/lang/Object;
    .param p3, "r"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "o",
            "p",
            "q",
            "r"
        }
    .end annotation

    .line 180
    move-object v0, p0

    check-cast v0, Ljava/lang/String;

    .line 181
    .local v0, "s":Ljava/lang/String;
    move-object v1, p1

    check-cast v1, Ljava/lang/CharSequence;

    .line 182
    .local v1, "cs":Ljava/lang/CharSequence;
    move-object v2, p2

    check-cast v2, [I

    .line 183
    .local v2, "ints":[I
    move-object v3, p3

    check-cast v3, [Ljava/lang/String;

    .line 184
    .local v3, "strs":[Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v4

    invoke-interface {v1}, Ljava/lang/CharSequence;->length()I

    move-result v5

    add-int/2addr v4, v5

    array-length v5, v2

    add-int/2addr v4, v5

    array-length v5, v3

    add-int/2addr v4, v5

    return v4
.end method

.method public static chain(D)B
    .registers 4
    .param p0, "x"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 109
    double-to-float v0, p0

    float-to-long v0, v0

    long-to-int v0, v0

    int-to-byte v0, v0

    return v0
.end method

.method public static charOps(CC)C
    .registers 5
    .param p0, "a"    # C
    .param p1, "b"    # C
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 133
    add-int/lit8 v0, p0, 0x1

    int-to-char v0, v0

    .line 134
    .local v0, "next":C
    add-int v1, v0, p1

    invoke-static {p0}, Ljava/lang/Character;->toUpperCase(C)C

    move-result v2

    add-int/2addr v1, v2

    int-to-char v1, v1

    return v1
.end method

.method public static classLiterals()[Ljava/lang/Class;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()[",
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation

    .line 189
    const/16 v0, 0xb

    new-array v0, v0, [Ljava/lang/Class;

    const/4 v1, 0x0

    sget-object v2, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x1

    sget-object v2, Ljava/lang/Long;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x2

    sget-object v2, Ljava/lang/Boolean;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x3

    sget-object v2, Ljava/lang/Void;->TYPE:Ljava/lang/Class;

    aput-object v2, v0, v1

    const/4 v1, 0x4

    const-class v2, Ljava/lang/String;

    aput-object v2, v0, v1

    const/4 v1, 0x5

    const-class v2, [I

    aput-object v2, v0, v1

    const/4 v1, 0x6

    const-class v2, [Lfx/java/types/Types;

    aput-object v2, v0, v1

    const/4 v1, 0x7

    const-class v2, Lfx/java/types/Types;

    aput-object v2, v0, v1

    const/16 v1, 0x8

    const-class v2, Ljava/lang/Object;

    aput-object v2, v0, v1

    const/16 v1, 0x9

    const-class v2, [[J

    aput-object v2, v0, v1

    const/16 v1, 0xa

    const-class v2, Ljava/lang/Runnable;

    aput-object v2, v0, v1

    return-object v0
.end method

.method public static copyStatic(Lfx/java/types/Types;)V
    .registers 3
    .param p0, "from"    # Lfx/java/types/Types;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "from"
        }
    .end annotation

    .line 47
    iget-byte v0, p0, Lfx/java/types/Types;->b:B

    sput-byte v0, Lfx/java/types/Types;->sb:B

    .line 48
    iget-short v0, p0, Lfx/java/types/Types;->s:S

    sput-short v0, Lfx/java/types/Types;->ss:S

    .line 49
    iget-char v0, p0, Lfx/java/types/Types;->c:C

    sput-char v0, Lfx/java/types/Types;->sc:C

    .line 50
    iget-boolean v0, p0, Lfx/java/types/Types;->z:Z

    sput-boolean v0, Lfx/java/types/Types;->sz:Z

    .line 51
    iget v0, p0, Lfx/java/types/Types;->i:I

    sput v0, Lfx/java/types/Types;->si:I

    .line 52
    iget-wide v0, p0, Lfx/java/types/Types;->l:J

    sput-wide v0, Lfx/java/types/Types;->sl:J

    .line 53
    iget v0, p0, Lfx/java/types/Types;->f:F

    sput v0, Lfx/java/types/Types;->sf:F

    .line 54
    iget-wide v0, p0, Lfx/java/types/Types;->d:D

    sput-wide v0, Lfx/java/types/Types;->sd:D

    .line 55
    iget-object v0, p0, Lfx/java/types/Types;->o:Ljava/lang/Object;

    sput-object v0, Lfx/java/types/Types;->so:Ljava/lang/Object;

    .line 56
    sget-byte v0, Lfx/java/types/Types;->sb:B

    iput-byte v0, p0, Lfx/java/types/Types;->b:B

    .line 57
    sget-short v0, Lfx/java/types/Types;->ss:S

    iput-short v0, p0, Lfx/java/types/Types;->s:S

    .line 58
    sget-char v0, Lfx/java/types/Types;->sc:C

    iput-char v0, p0, Lfx/java/types/Types;->c:C

    .line 59
    sget-boolean v0, Lfx/java/types/Types;->sz:Z

    iput-boolean v0, p0, Lfx/java/types/Types;->z:Z

    .line 60
    sget v0, Lfx/java/types/Types;->si:I

    iput v0, p0, Lfx/java/types/Types;->i:I

    .line 61
    sget-wide v0, Lfx/java/types/Types;->sl:J

    iput-wide v0, p0, Lfx/java/types/Types;->l:J

    .line 62
    sget v0, Lfx/java/types/Types;->sf:F

    iput v0, p0, Lfx/java/types/Types;->f:F

    .line 63
    sget-wide v0, Lfx/java/types/Types;->sd:D

    iput-wide v0, p0, Lfx/java/types/Types;->d:D

    .line 64
    sget-object v0, Lfx/java/types/Types;->so:Ljava/lang/Object;

    iput-object v0, p0, Lfx/java/types/Types;->o:Ljava/lang/Object;

    .line 65
    return-void
.end method

.method public static covariant([Ljava/lang/String;)[Ljava/lang/Object;
    .registers 2
    .param p0, "xs"    # [Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 225
    move-object v0, p0

    .line 226
    .local v0, "os":[Ljava/lang/Object;
    return-object v0
.end method

.method public static fromDouble(D)D
    .registers 8
    .param p0, "x"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 101
    double-to-int v0, p0

    .line 102
    .local v0, "i":I
    double-to-long v1, p0

    .line 103
    .local v1, "l":J
    double-to-float v3, p0

    .line 104
    .local v3, "f":F
    int-to-long v4, v0

    add-long/2addr v4, v1

    long-to-float v4, v4

    add-float/2addr v4, v3

    float-to-double v4, v4

    return-wide v4
.end method

.method public static fromFloat(F)D
    .registers 8
    .param p0, "x"    # F
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 93
    float-to-int v0, p0

    .line 94
    .local v0, "i":I
    float-to-long v1, p0

    .line 95
    .local v1, "l":J
    float-to-double v3, p0

    .line 96
    .local v3, "d":D
    int-to-long v5, v0

    add-long/2addr v5, v1

    long-to-double v5, v5

    add-double/2addr v5, v3

    return-wide v5
.end method

.method public static fromLong(J)D
    .registers 8
    .param p0, "x"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 85
    long-to-int v0, p0

    .line 86
    .local v0, "i":I
    long-to-float v1, p0

    .line 87
    .local v1, "f":F
    long-to-double v2, p0

    .line 88
    .local v2, "d":D
    int-to-float v4, v0

    add-float/2addr v4, v1

    float-to-double v4, v4

    add-double/2addr v4, v2

    return-wide v4
.end method

.method public static implicit(BSCIF)J
    .registers 11
    .param p0, "b"    # B
    .param p1, "s"    # S
    .param p2, "c"    # C
    .param p3, "i"    # I
    .param p4, "f"    # F
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "b",
            "s",
            "c",
            "i",
            "f"
        }
    .end annotation

    .line 114
    int-to-long v0, p0

    .line 115
    .local v0, "l":J
    int-to-long v2, p1

    add-long/2addr v0, v2

    .line 116
    int-to-long v2, p2

    add-long/2addr v0, v2

    .line 117
    int-to-float v2, p3

    mul-float/2addr v2, p4

    float-to-double v2, v2

    .line 118
    .local v2, "d":D
    double-to-long v4, v2

    add-long/2addr v4, v0

    return-wide v4
.end method

.method public static instanceTests(Ljava/lang/Object;)I
    .registers 3
    .param p0, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 159
    const/4 v0, 0x0

    .line 160
    .local v0, "r":I
    instance-of v1, p0, Ljava/lang/String;

    if-eqz v1, :cond_0

    .line 161
    or-int/lit8 v0, v0, 0x1

    .line 163
    :cond_0
    instance-of v1, p0, Ljava/lang/CharSequence;

    if-eqz v1, :cond_1

    .line 164
    or-int/lit8 v0, v0, 0x2

    .line 166
    :cond_1
    instance-of v1, p0, [I

    if-eqz v1, :cond_2

    .line 167
    or-int/lit8 v0, v0, 0x4

    .line 169
    :cond_2
    instance-of v1, p0, [Ljava/lang/Object;

    if-eqz v1, :cond_3

    .line 170
    or-int/lit8 v0, v0, 0x8

    .line 172
    :cond_3
    instance-of v1, p0, Lfx/java/types/Types;

    if-eqz v1, :cond_4

    .line 173
    or-int/lit8 v0, v0, 0x10

    .line 175
    :cond_4
    return v0
.end method

.method public static interleaved(IJID)D
    .registers 18
    .param p0, "a"    # I
    .param p1, "b"    # J
    .param p3, "c"    # I
    .param p4, "d"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d"
        }
    .end annotation

    .line 206
    add-int/lit8 v0, p0, 0x1

    .line 207
    .local v0, "x":I
    int-to-long v1, v0

    add-long/2addr v1, p1

    .line 208
    .local v1, "y":J
    add-int/lit8 v3, p3, 0x2

    .line 209
    .local v3, "w":I
    int-to-double v4, v3

    add-double v4, p4, v4

    .line 210
    .local v4, "v":D
    int-to-long v6, v3

    mul-long/2addr v6, v1

    .line 211
    .local v6, "k":J
    long-to-double v8, v6

    add-double/2addr v8, v4

    int-to-double v10, v0

    add-double/2addr v8, v10

    return-wide v8
.end method

.method public static narrowInt(I)I
    .registers 5
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 69
    int-to-byte v0, p0

    .line 70
    .local v0, "b":B
    int-to-char v1, p0

    .line 71
    .local v1, "c":C
    int-to-short v2, p0

    .line 72
    .local v2, "s":S
    add-int v3, v0, v1

    add-int/2addr v3, v2

    return v3
.end method

.method public static nulls(Z)Ljava/lang/String;
    .registers 4
    .param p0, "f"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "f"
        }
    .end annotation

    .line 231
    const/4 v0, 0x0

    .line 232
    .local v0, "s":Ljava/lang/String;
    const/4 v1, 0x0

    .line 233
    .local v1, "o":Ljava/lang/Object;
    if-nez v1, :cond_0

    const-string v2, "null"

    goto :goto_0

    :cond_0
    move-object v2, v0

    :goto_0
    return-object v2
.end method

.method public static oddPairs(IJIDJ)J
    .registers 17
    .param p0, "a"    # I
    .param p1, "b"    # J
    .param p3, "c"    # I
    .param p4, "d"    # D
    .param p6, "e"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e"
        }
    .end annotation

    .line 197
    add-long v0, p1, p6

    .line 198
    .local v0, "r":J
    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    mul-double/2addr v2, p4

    .line 199
    .local v2, "q":D
    add-int v4, p0, p3

    .line 200
    .local v4, "t":I
    double-to-long v5, v2

    add-long/2addr v5, v0

    .line 201
    .local v5, "u":J
    int-to-long v7, v4

    add-long/2addr v7, v5

    return-wide v7
.end method

.method public static shortOps(SS)S
    .registers 4
    .param p0, "a"    # S
    .param p1, "b"    # S
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 129
    mul-int v0, p0, p1

    shr-int/lit8 v1, p0, 0x1

    sub-int/2addr v0, v1

    int-to-short v0, v0

    return v0
.end method

.method public static specials(I)D
    .registers 9
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 243
    const/high16 v0, -0x80000000

    .line 244
    .local v0, "min":I
    const-wide/high16 v1, -0x8000000000000000L

    .line 245
    .local v1, "negZero":D
    const/high16 v3, 0x7fc00000    # Float.NaN

    .line 246
    .local v3, "nan":F
    int-to-double v4, v0

    add-double/2addr v4, v1

    float-to-double v6, v3

    add-double/2addr v4, v6

    int-to-double v6, p0

    add-double/2addr v4, v6

    return-wide v4
.end method

.method public static unboxAll(Ljava/lang/Boolean;Ljava/lang/Byte;Ljava/lang/Character;Ljava/lang/Short;Ljava/lang/Integer;Ljava/lang/Long;Ljava/lang/Float;Ljava/lang/Double;)D
    .registers 12
    .param p0, "z"    # Ljava/lang/Boolean;
    .param p1, "b"    # Ljava/lang/Byte;
    .param p2, "c"    # Ljava/lang/Character;
    .param p3, "s"    # Ljava/lang/Short;
    .param p4, "i"    # Ljava/lang/Integer;
    .param p5, "l"    # Ljava/lang/Long;
    .param p6, "f"    # Ljava/lang/Float;
    .param p7, "d"    # Ljava/lang/Double;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "z",
            "b",
            "c",
            "s",
            "i",
            "l",
            "f",
            "d"
        }
    .end annotation

    .line 220
    invoke-virtual {p0}, Ljava/lang/Boolean;->booleanValue()Z

    move-result v0

    invoke-virtual {p1}, Ljava/lang/Byte;->byteValue()B

    move-result v1

    add-int/2addr v0, v1

    invoke-virtual {p2}, Ljava/lang/Character;->charValue()C

    move-result v1

    add-int/2addr v0, v1

    invoke-virtual {p3}, Ljava/lang/Short;->shortValue()S

    move-result v1

    add-int/2addr v0, v1

    invoke-virtual {p4}, Ljava/lang/Integer;->intValue()I

    move-result v1

    add-int/2addr v0, v1

    int-to-long v0, v0

    invoke-virtual {p5}, Ljava/lang/Long;->longValue()J

    move-result-wide v2

    add-long/2addr v0, v2

    long-to-float v0, v0

    invoke-virtual {p6}, Ljava/lang/Float;->floatValue()F

    move-result v1

    add-float/2addr v0, v1

    float-to-double v0, v0

    invoke-virtual {p7}, Ljava/lang/Double;->doubleValue()D

    move-result-wide v2

    add-double/2addr v0, v2

    return-wide v0
.end method

.method public static unsigned(BCS)I
    .registers 5
    .param p0, "b"    # B
    .param p1, "c"    # C
    .param p2, "s"    # S
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "b",
            "c",
            "s"
        }
    .end annotation

    .line 238
    and-int/lit16 v0, p0, 0xff

    add-int/2addr v0, p1

    const v1, 0xffff

    and-int/2addr v1, p2

    add-int/2addr v0, v1

    return v0
.end method

.method public static widenInt(I)D
    .registers 8
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 77
    int-to-long v0, p0

    .line 78
    .local v0, "l":J
    int-to-float v2, p0

    .line 79
    .local v2, "f":F
    int-to-double v3, p0

    .line 80
    .local v3, "d":D
    long-to-float v5, v0

    add-float/2addr v5, v2

    float-to-double v5, v5

    add-double/2addr v5, v3

    return-wide v5
.end method


# virtual methods
.method public compoundNarrow(I)V
    .registers 6
    .param p1, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 139
    iget-byte v0, p0, Lfx/java/types/Types;->b:B

    add-int/2addr v0, p1

    int-to-byte v0, v0

    iput-byte v0, p0, Lfx/java/types/Types;->b:B

    .line 140
    iget-short v0, p0, Lfx/java/types/Types;->s:S

    sub-int/2addr v0, p1

    int-to-short v0, v0

    iput-short v0, p0, Lfx/java/types/Types;->s:S

    .line 141
    iget-char v0, p0, Lfx/java/types/Types;->c:C

    mul-int/lit8 v0, v0, 0x2

    int-to-char v0, v0

    iput-char v0, p0, Lfx/java/types/Types;->c:C

    .line 142
    iget v0, p0, Lfx/java/types/Types;->i:I

    shl-int/2addr v0, p1

    iput v0, p0, Lfx/java/types/Types;->i:I

    .line 143
    iget-wide v0, p0, Lfx/java/types/Types;->l:J

    int-to-long v2, p1

    or-long/2addr v0, v2

    iput-wide v0, p0, Lfx/java/types/Types;->l:J

    .line 144
    iget v0, p0, Lfx/java/types/Types;->f:F

    int-to-float v1, p1

    div-float/2addr v0, v1

    iput v0, p0, Lfx/java/types/Types;->f:F

    .line 145
    iget-wide v0, p0, Lfx/java/types/Types;->d:D

    int-to-double v2, p1

    rem-double/2addr v0, v2

    iput-wide v0, p0, Lfx/java/types/Types;->d:D

    .line 146
    return-void
.end method

.method public copyInstance(Lfx/java/types/Types;)V
    .registers 4
    .param p1, "other"    # Lfx/java/types/Types;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    .line 31
    iget-byte v0, p1, Lfx/java/types/Types;->b:B

    iput-byte v0, p0, Lfx/java/types/Types;->b:B

    .line 32
    iget-short v0, p1, Lfx/java/types/Types;->s:S

    iput-short v0, p0, Lfx/java/types/Types;->s:S

    .line 33
    iget-char v0, p1, Lfx/java/types/Types;->c:C

    iput-char v0, p0, Lfx/java/types/Types;->c:C

    .line 34
    iget-boolean v0, p1, Lfx/java/types/Types;->z:Z

    iput-boolean v0, p0, Lfx/java/types/Types;->z:Z

    .line 35
    iget v0, p1, Lfx/java/types/Types;->i:I

    iput v0, p0, Lfx/java/types/Types;->i:I

    .line 36
    iget-wide v0, p1, Lfx/java/types/Types;->l:J

    iput-wide v0, p0, Lfx/java/types/Types;->l:J

    .line 37
    iget v0, p1, Lfx/java/types/Types;->f:F

    iput v0, p0, Lfx/java/types/Types;->f:F

    .line 38
    iget-wide v0, p1, Lfx/java/types/Types;->d:D

    iput-wide v0, p0, Lfx/java/types/Types;->d:D

    .line 39
    iget-object v0, p1, Lfx/java/types/Types;->o:Ljava/lang/Object;

    iput-object v0, p0, Lfx/java/types/Types;->o:Ljava/lang/Object;

    .line 40
    iget-object v0, p1, Lfx/java/types/Types;->str:Ljava/lang/String;

    iput-object v0, p0, Lfx/java/types/Types;->str:Ljava/lang/String;

    .line 41
    iget-object v0, p1, Lfx/java/types/Types;->ia:[I

    iput-object v0, p0, Lfx/java/types/Types;->ia:[I

    .line 42
    iget-object v0, p1, Lfx/java/types/Types;->la:[[J

    iput-object v0, p0, Lfx/java/types/Types;->la:[[J

    .line 43
    return-void
.end method
