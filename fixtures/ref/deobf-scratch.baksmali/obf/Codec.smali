.class public final Lobf/Codec;
.super Ljava/lang/Object;
.source "Codec.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 18
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 19
    return-void
.end method

.method public static decode(Ljava/lang/String;)[B
    .registers 6
    .param p0, "hex"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "hex"
        }
    .end annotation

    .line 7
    new-instance v0, Lobf/HexSink;

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v1

    new-array v1, v1, [B

    invoke-direct {v0, v1}, Lobf/HexSink;-><init>([B)V

    .line 8
    .local v0, "sink":Lobf/HexSink;
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v2

    if-ge v1, v2, :cond_1

    .line 9
    invoke-virtual {p0, v1}, Ljava/lang/String;->charAt(I)C

    move-result v2

    .line 10
    .local v2, "c":C
    const/16 v3, 0x39

    if-gt v2, v3, :cond_0

    add-int/lit8 v3, v2, -0x30

    goto :goto_1

    :cond_0
    add-int/lit8 v3, v2, -0x61

    add-int/lit8 v3, v3, 0xa

    .line 11
    .local v3, "v":I
    :goto_1
    invoke-virtual {v0, v3}, Lobf/HexSink;->push(I)V

    .line 8
    .end local v2    # "c":C
    .end local v3    # "v":I
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 13
    .end local v1    # "i":I
    :cond_1
    iget v1, v0, Lobf/HexSink;->op:I

    new-array v1, v1, [B

    .line 14
    .local v1, "trimmed":[B
    iget-object v2, v0, Lobf/HexSink;->out:[B

    iget v3, v0, Lobf/HexSink;->op:I

    const/4 v4, 0x0

    invoke-static {v2, v4, v1, v4, v3}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    .line 15
    return-object v1
.end method
