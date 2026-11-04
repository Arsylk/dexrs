.class public final Lfx/kotlin/classes/Outer$Inner;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "Inner"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0005\u0008\u0086\u0004\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u0006\u0010\u0008\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/classes/Outer$Inner;",
        "",
        "extra",
        "",
        "<init>",
        "(Lfx/kotlin/classes/Outer;I)V",
        "getExtra",
        "()I",
        "total"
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
.field private final extra:I

.field final synthetic this$0:Lfx/kotlin/classes/Outer;


# direct methods
.method public constructor <init>(Lfx/kotlin/classes/Outer;I)V
    .registers 3

    .line 82
    iput-object p1, p0, Lfx/kotlin/classes/Outer$Inner;->this$0:Lfx/kotlin/classes/Outer;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p2, p0, Lfx/kotlin/classes/Outer$Inner;->extra:I

    return-void
.end method


# virtual methods
.method public final getExtra()I
    .registers 1

    .line 82
    iget p0, p0, Lfx/kotlin/classes/Outer$Inner;->extra:I

    return p0
.end method

.method public final total()I
    .registers 2

    .line 83
    iget-object v0, p0, Lfx/kotlin/classes/Outer$Inner;->this$0:Lfx/kotlin/classes/Outer;

    invoke-virtual {v0}, Lfx/kotlin/classes/Outer;->getBase()I

    move-result v0

    iget p0, p0, Lfx/kotlin/classes/Outer$Inner;->extra:I

    add-int/2addr v0, p0

    return v0
.end method
