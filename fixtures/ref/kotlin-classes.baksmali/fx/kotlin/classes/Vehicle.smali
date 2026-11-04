.class public Lfx/kotlin/classes/Vehicle;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0004\n\u0002\u0010\u000e\n\u0002\u0008\u0008\u0008\u0016\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005B\t\u0008\u0016\u00a2\u0006\u0004\u0008\u0004\u0010\u0006B\u0019\u0008\u0016\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0007\u001a\u00020\u0008\u00a2\u0006\u0004\u0008\u0004\u0010\tR\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\n\u0010\u000bR\u001a\u0010\u000c\u001a\u00020\u0008X\u0086\u000e\u00a2\u0006\u000e\n\u0000\u001a\u0004\u0008\r\u0010\u000e\"\u0004\u0008\u000f\u0010\u0010"
    }
    d2 = {
        "Lfx/kotlin/classes/Vehicle;",
        "",
        "wheels",
        "",
        "<init>",
        "(I)V",
        "()V",
        "tag",
        "",
        "(ILjava/lang/String;)V",
        "getWheels",
        "()I",
        "log",
        "getLog",
        "()Ljava/lang/String;",
        "setLog",
        "(Ljava/lang/String;)V"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private log:Ljava/lang/String;

.field private final wheels:I


# direct methods
.method public constructor <init>()V
    .registers 3

    .line 118
    const/4 v0, 0x4

    invoke-direct {p0, v0}, Lfx/kotlin/classes/Vehicle;-><init>(I)V

    .line 119
    iget-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ";secondary"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    iput-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    .line 120
    return-void
.end method

.method public constructor <init>(I)V
    .registers 5
    .param p1, "wheels"    # I

    .line 111
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/classes/Vehicle;->wheels:I

    .line 112
    const-string v0, ""

    iput-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    .line 114
    nop

    .line 115
    iget-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    iget v1, p0, Lfx/kotlin/classes/Vehicle;->wheels:I

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, "init("

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ")"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    iput-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    .line 116
    nop

    .line 111
    return-void
.end method

.method public constructor <init>(ILjava/lang/String;)V
    .registers 5
    .param p1, "wheels"    # I
    .param p2, "tag"    # Ljava/lang/String;

    const-string v0, "tag"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 122
    invoke-direct {p0, p1}, Lfx/kotlin/classes/Vehicle;-><init>(I)V

    .line 123
    iget-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ";"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    iput-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    .line 124
    return-void
.end method


# virtual methods
.method public final getLog()Ljava/lang/String;
    .registers 2

    .line 112
    iget-object v0, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    return-object v0
.end method

.method public final getWheels()I
    .registers 2

    .line 111
    iget v0, p0, Lfx/kotlin/classes/Vehicle;->wheels:I

    return v0
.end method

.method public final setLog(Ljava/lang/String;)V
    .registers 3
    .param p1, "<set-?>"    # Ljava/lang/String;

    const-string v0, "<set-?>"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 112
    iput-object p1, p0, Lfx/kotlin/classes/Vehicle;->log:Ljava/lang/String;

    return-void
.end method
