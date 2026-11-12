.class public Lbl/Outer$In;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lbl/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1
    name = "In"
.end annotation

.field final synthetic this$0:Lbl/Outer;

.field public n:I

.method public constructor <init>(Lbl/Outer;I)V
    .registers 3
    iput-object p1, p0, Lbl/Outer$In;->this$0:Lbl/Outer;
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p2, p0, Lbl/Outer$In;->n:I
    return-void
.end method
