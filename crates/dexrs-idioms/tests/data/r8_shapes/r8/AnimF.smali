.class public final Lr8/AnimF;
.super Landroid/animation/AnimatorListenerAdapter;
.source "SourceFile"

# hink androidx.recyclerview.widget.f (DefaultItemAnimator's listener): R8 stores the
# captures before AnimatorListenerAdapter(), which keeps this to itself, and the class
# overrides onAnimationEnd and onAnimationStart.

.field public final synthetic a:Ljava/lang/Object;

.field public final synthetic b:Landroid/view/ViewPropertyAnimator;

.field public final synthetic c:Landroid/view/View;

.field public final synthetic d:Ljava/util/ArrayList;

.method public constructor <init>(Ljava/util/ArrayList;Ljava/lang/Object;Landroid/view/ViewPropertyAnimator;Landroid/view/View;)V
    .registers 5
    iput-object p1, p0, Lr8/AnimF;->d:Ljava/util/ArrayList;
    iput-object p2, p0, Lr8/AnimF;->a:Ljava/lang/Object;
    iput-object p3, p0, Lr8/AnimF;->b:Landroid/view/ViewPropertyAnimator;
    iput-object p4, p0, Lr8/AnimF;->c:Landroid/view/View;
    invoke-direct {p0}, Landroid/animation/AnimatorListenerAdapter;-><init>()V
    return-void
.end method

.method public final onAnimationEnd(Landroid/animation/Animator;)V
    .registers 3
    iget-object p1, p0, Lr8/AnimF;->b:Landroid/view/ViewPropertyAnimator;
    const/4 v0, 0x0
    invoke-virtual {p1, v0}, Landroid/view/ViewPropertyAnimator;->setListener(Landroid/animation/Animator$AnimatorListener;)Landroid/view/ViewPropertyAnimator;
    iget-object p1, p0, Lr8/AnimF;->c:Landroid/view/View;
    const/high16 v0, 0x3f800000    # 1.0f
    invoke-virtual {p1, v0}, Landroid/view/View;->setAlpha(F)V
    iget-object p1, p0, Lr8/AnimF;->d:Ljava/util/ArrayList;
    iget-object v0, p0, Lr8/AnimF;->a:Ljava/lang/Object;
    invoke-virtual {p1, v0}, Ljava/util/ArrayList;->remove(Ljava/lang/Object;)Z
    return-void
.end method

.method public final onAnimationStart(Landroid/animation/Animator;)V
    .registers 2
    iget-object p1, p0, Lr8/AnimF;->d:Ljava/util/ArrayList;
    invoke-static {p1}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    return-void
.end method
