.class Lobf/HexSink;
.super Ljava/lang/Object;
.source "SourceFile"


# instance fields
.field private half:I

.field private have:Z

.field op:I

.field final out:[B


# direct methods
.method public constructor <init>([B)V
    .registers 2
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

    return-void
.end method


# virtual methods
.method public push(I)V
    .registers 6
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

    return-void

    .line 25
    :cond_0
    iget-object v0, p0, Lobf/HexSink;->out:[B

    iget v2, p0, Lobf/HexSink;->op:I

    iget v3, p0, Lobf/HexSink;->half:I

    shl-int/lit8 v3, v3, 0x4

    or-int/2addr v3, p1

    int-to-byte p1, v3

    aput-byte p1, v0, v2

    add-int/2addr v2, v1

    .line 26
    iput v2, p0, Lobf/HexSink;->op:I

    const/4 p1, 0x0

    .line 27
    iput-boolean p1, p0, Lobf/HexSink;->have:Z

    return-void
.end method
