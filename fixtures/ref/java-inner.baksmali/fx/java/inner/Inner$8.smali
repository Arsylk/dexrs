.class public final synthetic Lfx/java/inner/Inner$8;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Lfx/java/inner/Inner$Op;


# annotations
.annotation runtime Lcom/android/tools/r8/annotations/LambdaMethod;
    holder = "Lfx/java/inner/Inner;"
    method = "lambda$lambda$0"
    proto = "(II)I"
.end annotation


# instance fields
.field public final synthetic f$0:Lfx/java/inner/Inner;

.field public final synthetic f$1:I


# direct methods
.method public synthetic constructor <init>(Lfx/java/inner/Inner;I)V
    .registers 3

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/java/inner/Inner$8;->f$0:Lfx/java/inner/Inner;

    iput p2, p0, Lfx/java/inner/Inner$8;->f$1:I

    return-void
.end method


# virtual methods
.method public final apply(I)I
    .registers 4

    .line 0
    iget-object v0, p0, Lfx/java/inner/Inner$8;->f$0:Lfx/java/inner/Inner;

    iget v1, p0, Lfx/java/inner/Inner$8;->f$1:I

    invoke-static {v0, v1, p1}, Lfx/java/inner/Inner;->$r8$lambda$SseuJU-AOOBgF69222ol1w0jKgU(Lfx/java/inner/Inner;II)I

    move-result p1

    return p1
.end method
