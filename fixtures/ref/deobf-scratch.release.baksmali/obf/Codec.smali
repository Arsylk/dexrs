.class public final Lobf/Codec;
.super Ljava/lang/Object;
.source "Codec.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 18
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static decode(Ljava/lang/String;)[B
    .registers 6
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

    const/4 v1, 0x0

    const/4 v2, 0x0

    .line 8
    :goto_0
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v3

    if-ge v2, v3, :cond_1

    .line 9
    invoke-virtual {p0, v2}, Ljava/lang/String;->charAt(I)C

    move-result v3

    const/16 v4, 0x39

    if-gt v3, v4, :cond_0

    add-int/lit8 v3, v3, -0x30

    goto :goto_1

    :cond_0
    add-int/lit8 v3, v3, -0x57

    .line 11
    :goto_1
    invoke-virtual {v0, v3}, Lobf/HexSink;->push(I)V

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 13
    :cond_1
    iget p0, v0, Lobf/HexSink;->op:I

    new-array p0, p0, [B

    .line 14
    iget-object v2, v0, Lobf/HexSink;->out:[B

    iget v0, v0, Lobf/HexSink;->op:I

    invoke-static {v2, v1, p0, v1, v0}, Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V

    return-object p0
.end method
