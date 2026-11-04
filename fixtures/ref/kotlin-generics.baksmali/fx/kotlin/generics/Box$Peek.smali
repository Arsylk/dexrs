.class public final Lfx/kotlin/generics/Box$Peek;
.super Ljava/lang/Object;
.source "Generics.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/generics/Box;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x11
    name = "Peek"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000c\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0004\u0008\u0086\u0004\u0018\u00002\u00020\u0001B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u000b\u0010\u0004\u001a\u00028\u0000\u00a2\u0006\u0002\u0010\u0005"
    }
    d2 = {
        "Lfx/kotlin/generics/Box$Peek;",
        "",
        "<init>",
        "(Lfx/kotlin/generics/Box;)V",
        "get",
        "()Ljava/lang/Comparable;"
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
.field final synthetic this$0:Lfx/kotlin/generics/Box;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lfx/kotlin/generics/Box<",
            "TT;>;"
        }
    .end annotation
.end field


# direct methods
.method public constructor <init>(Lfx/kotlin/generics/Box;)V
    .registers 2
    .param p1, "this$0"    # Lfx/kotlin/generics/Box;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 28
    iput-object p1, p0, Lfx/kotlin/generics/Box$Peek;->this$0:Lfx/kotlin/generics/Box;

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final get()Ljava/lang/Comparable;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TT;"
        }
    .end annotation

    .line 29
    iget-object v0, p0, Lfx/kotlin/generics/Box$Peek;->this$0:Lfx/kotlin/generics/Box;

    invoke-virtual {v0}, Lfx/kotlin/generics/Box;->getValue()Ljava/lang/Comparable;

    move-result-object v0

    return-object v0
.end method
