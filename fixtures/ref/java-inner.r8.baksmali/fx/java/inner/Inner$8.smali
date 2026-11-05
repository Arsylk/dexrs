.class public final synthetic Lfx/java/inner/Inner$8;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lfx/java/inner/Inner$Op;


# instance fields
.field public final synthetic f$0:Lfx/java/inner/Inner;

.field public final synthetic f$1:I


# direct methods
.method public synthetic constructor <init>(Lfx/java/inner/Inner;I)V
    .registers 3

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/java/inner/Inner$8;->f$0:Lfx/java/inner/Inner;

    iput p2, p0, Lfx/java/inner/Inner$8;->f$1:I

    return-void
.end method


# virtual methods
.method public final apply(I)I
    .registers 3

    iget-object v0, p0, Lfx/java/inner/Inner$8;->f$0:Lfx/java/inner/Inner;

    iget p0, p0, Lfx/java/inner/Inner$8;->f$1:I

    invoke-static {v0, p0, p1}, Lfx/java/inner/Inner;->$r8$lambda$SseuJU-AOOBgF69222ol1w0jKgU(Lfx/java/inner/Inner;II)I

    move-result p0

    return p0
.end method
