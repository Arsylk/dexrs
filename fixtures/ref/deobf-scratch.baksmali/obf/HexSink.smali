.class Lobf/HexSink;
.super Ljava/lang/Object;
.source "HexSink.java"


# instance fields
.field private half:I

.field private have:Z

.field op:I

.field final out:[B


# direct methods
.method constructor <init>([B)V
    .registers 2
    .param p1, "out"    # [B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "out"
        }
    .end annotation

    .line 16
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 17
    iput-object p1, p0, Lobf/HexSink;->out:[B

    .line 18
    return-void
.end method


# virtual methods
.method push(I)V
    .registers 6
    .param p1, "nibble"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "nibble"
        }
    .end annotation

    .line 21
    iget-boolean v0, p0, Lobf/HexSink;->have:Z

    const/4 v1, 0x1

    if-nez v0, :cond_0

    .line 22
    iput p1, p0, Lobf/HexSink;->half:I

    .line 23
    iput-boolean v1, p0, Lobf/HexSink;->have:Z

    goto :goto_0

    .line 25
    :cond_0
    iget-object v0, p0, Lobf/HexSink;->out:[B

    iget v2, p0, Lobf/HexSink;->op:I

    iget v3, p0, Lobf/HexSink;->half:I

    shl-int/lit8 v3, v3, 0x4

    or-int/2addr v3, p1

    int-to-byte v3, v3

    aput-byte v3, v0, v2

    .line 26
    iget v0, p0, Lobf/HexSink;->op:I

    add-int/2addr v0, v1

    iput v0, p0, Lobf/HexSink;->op:I

    .line 27
    const/4 v0, 0x0

    iput-boolean v0, p0, Lobf/HexSink;->have:Z

    .line 29
    :goto_0
    return-void
.end method
