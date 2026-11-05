.class public final Lfx/java/java17/Patterns$Node;
.super Ljava/lang/Object;
.source "Patterns.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Patterns;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Node"
.end annotation


# instance fields
.field final next:Ljava/lang/Object;

.field final value:I


# direct methods
.method public constructor <init>(Ljava/lang/Object;I)V
    .registers 3
    .param p1, "next"    # Ljava/lang/Object;
    .param p2, "value"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "next",
            "value"
        }
    .end annotation

    .line 21
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 22
    iput-object p1, p0, Lfx/java/java17/Patterns$Node;->next:Ljava/lang/Object;

    .line 23
    iput p2, p0, Lfx/java/java17/Patterns$Node;->value:I

    .line 24
    return-void
.end method
